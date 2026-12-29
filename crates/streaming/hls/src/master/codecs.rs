//! The codecs a variant announces: the video's and the audio's codec strings, the HDR and Dolby Vision signals.

use super::query::{Query, requested_profile};
use larafin_db::{MediaStream, video_color_range};

/// The pixels of the largest frame of H.264 level 4.1: 8 192 macroblocks of 256 pixels (Table A-1 of the H.264 standard).
const H264_LEVEL_4_1_PIXELS: i64 = 8_192 * 256;

/// The pixels of HEVC level 4's frame: MaxLumaPs of Table A.6 of H.265.
const HEVC_LEVEL_4_PIXELS: i64 = 2_228_224;

/// `GetPlaylistVideoCodecs`, with the level `GetOutputVideoCodecLevel` gives. An encoded picture announced `size` past 1080p
/// takes at least the level its frame size needs (H.264 5.1, HEVC 5), a higher level asked stays.
pub(crate) fn video_codecs(query: &Query, v: &MediaStream, copy: bool, codec: &str, level: Option<i64>, size: Option<(i64, i64)>) -> String {
    let asked = |c: &str| query.get("Level").or_else(|| query.get(&format!("{c}-level")));
    let level = level.or_else(|| match copy {
        true => v.level.filter(|l| l.fract() == 0.0).map(|l| l as i64),
        false => {
            let (asked, default, cap) = match codec {
                "hevc" => (asked("h265").or_else(|| asked("hevc")), "120", 150.0),
                "av1" => (asked("av1"), "19", 15.0),
                _ => (asked(codec), "41", 51.0),
            };
            let asked = asked.unwrap_or_else(|| default.to_owned());
            let parsed: f64 = asked.parse().ok()?;
            // A picture larger than the level holds needs the level that holds it: H.264 4.1 holds `H264_LEVEL_4_1_PIXELS` pixels, HEVC 4
            // `HEVC_LEVEL_4_PIXELS`.
            let floor = size.and_then(|(w, h)| match codec {
                "hevc" | "h265" => (w * h > HEVC_LEVEL_4_PIXELS).then_some(150),
                "h264" => (w * h > H264_LEVEL_4_1_PIXELS).then_some(51),
                _ => None,
            });
            let level = if parsed < 0.0 || parsed >= cap { Some(cap as i64) } else { asked.parse().ok() };
            level.map(|l| match floor {
                Some(floor) if l != 0 => l.max(floor),
                _ => l,
            })
        }
    });
    let Some(level) = level.filter(|l| *l != 0) else {
        return String::new();
    };
    let profile = v
        .profile
        .clone()
        .filter(|p| copy && !p.is_empty())
        .or_else(|| requested_profile(query, if codec == "h265" { "hevc" } else { codec }))
        .unwrap_or_default()
        .to_ascii_lowercase();
    match codec {
        "h264" => {
            let p = match profile.as_str() {
                "high" => "6400",
                "main" => "4D40",
                "baseline" => "42E0",
                _ => "4240",
            };
            format!("avc1.{p}{level:02X}")
        }
        "hevc" | "h265" => format!(
            "hvc1.{}.L{level}.B0",
            if matches!(profile.as_str(), "main10" | "main 10") {
                "2.4"
            } else {
                "1.4"
            }
        ),
        "av1" => {
            let p = match profile.as_str() {
                "high" => 1,
                "professional" => 2,
                _ => 0,
            };
            let level = if (1..=31).contains(&level) { level } else { 19 };
            let depth = v.bit_depth.filter(|d| copy && matches!(d, 8 | 10 | 12)).unwrap_or(8);
            format!("av01.{p}.{level:02}M.{depth:02}")
        }
        // shortcut: a copied VP9 gets no codec string, as long as no client copies VP9 over HLS.
        _ => String::new(),
    }
}

pub(crate) fn yes(on: bool) -> &'static str {
    if on { "YES" } else { "NO" }
}

pub(crate) fn hdr(v: &MediaStream) -> bool {
    video_color_range(v).0 == "HDR"
}

/// `HlsCodecStringHelpers.GetDoviString`: "dvh1.08.06", or "dav1.10.06" for AV1.
pub(crate) fn dovi_codec(profile: i64, level: i64, codec: &str) -> String {
    format!(
        "{}.{profile:02}.{level:02}",
        if codec.eq_ignore_ascii_case("av1") {
            "dav1"
        } else {
            "dvh1"
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(kind: &str, codec: &str) -> MediaStream {
        MediaStream {
            kind: kind.into(),
            codec: Some(codec.into()),
            index: Some(0),
            ..Default::default()
        }
    }

    #[test]
    fn video_codec_strings_follow_hls_codec_string_helpers() {
        let query = Query::parse("h264-profile=high%7Cmain&hevc-level=153&StartTimeTicks=5");
        let mut v = stream("Video", "h264");
        assert_eq!(video_codecs(&query, &v, false, "h264", None, None), "avc1.640029");
        assert_eq!(video_codecs(&query, &v, false, "hevc", None, None), "hvc1.1.4.L150.B0");
        (v.profile, v.level) = (Some("Main 10".into()), Some(153.0));
        assert_eq!(video_codecs(&query, &v, true, "hevc", None, None), "hvc1.2.4.L153.B0");
        assert_eq!(video_codecs(&query, &v, true, "hevc", Some(150), None), "hvc1.2.4.L150.B0");
        assert_eq!(query.url(), "main.m3u8?h264-profile=high%7Cmain&hevc-level=153");
    }
}
