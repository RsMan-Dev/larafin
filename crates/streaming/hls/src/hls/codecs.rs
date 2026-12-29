use larafin_db::{MediaStream, TEXT_SUBTITLE_CODECS, video_color_range};

use super::output::Output;

/// Jellyfin's `Shift*CodecsIfNeeded`: the first codecs that are `moved` go to the end, unless all of them are.
/// `VideoRangeType` condition: a client that lists its ranges for the codec gets the copy only of one it shows;
/// a Dolby Vision stream with a fallback layer plays as that layer.
pub(crate) fn shows_range(o: &Output, v: &MediaStream) -> bool {
    let listed = match v.codec.as_deref() {
        Some("hevc" | "h265") => &o.hevc_range_type,
        Some("av1") => &o.av1_range_type,
        Some("vp9") => &o.vp9_range_type,
        _ => return true,
    };
    let Some(listed) = listed.as_deref() else { return true };
    let range = video_color_range(v).1;
    let fallback = range.strip_prefix("DOVIWith");
    // HDR10+ plays as HDR10 on a screen without the dynamic metadata, as Jellyfin's CanStreamCopyVideo allows.
    let static_layer = matches!(range, "HDR10Plus" | "DOVIWithHDR10Plus").then_some("HDR10");
    listed.split([',', '|']).map(str::trim).any(|r| {
        r.eq_ignore_ascii_case(range)
            || [fallback, static_layer]
                .into_iter()
                .flatten()
                .any(|f| r.eq_ignore_ascii_case(f))
    })
}

/// Jellyfin's profile order per codec (`GetVideoProfileScore`): a source profile ranked above the asked one is not copied.
const PROFILE_RANKS: [(&str, &[&str]); 3] = [
    (
        "h264",
        &[
            "constrainedbaseline",
            "baseline",
            "extended",
            "main",
            "high",
            "progressivehigh",
            "constrainedhigh",
            "high10",
        ],
    ),
    ("hevc", &["main", "main10"]),
    ("av1", &["main", "high", "professional"]),
];

/// The profile, level, bit depth and interlacing checks of Jellyfin's `CanStreamCopyVideo`, from the `{codec}-*` options.
pub(crate) fn within_codec_limits(o: &Output, v: &MediaStream) -> bool {
    let codec = match v.codec.as_deref() {
        Some("h265") => "hevc",
        Some(c) => c,
        None => return false,
    };
    let (profile, level, depth, deinterlace) = match codec {
        "h264" => (
            &o.h264_profile,
            &o.h264_level,
            &o.h264_video_bit_depth,
            &o.h264_deinterlace,
        ),
        "hevc" => (
            &o.hevc_profile,
            &o.hevc_level,
            &o.hevc_video_bit_depth,
            &o.hevc_deinterlace,
        ),
        "av1" => (&o.av1_profile, &o.av1_level, &o.av1_video_bit_depth, &None),
        _ => (&None, &None, &None, &None),
    };
    let squash = |p: &str| p.replace(' ', "").to_ascii_lowercase();
    let rank = |p: &str| {
        PROFILE_RANKS
            .iter()
            .find(|(c, _)| *c == codec)
            .and_then(|(_, ranks)| ranks.iter().position(|r| *r == squash(p)))
    };
    let asked: Vec<String> = profile
        .as_deref()
        .unwrap_or_default()
        .split([',', '|'])
        .map(squash)
        .filter(|p| !p.is_empty())
        .collect();
    let profile_ok = match (asked.first(), v.profile.as_deref().filter(|p| !p.is_empty())) {
        (Some(first), Some(source)) if !asked.contains(&squash(source)) => {
            rank(source).is_some_and(|s| rank(first).is_some_and(|f| s <= f))
        }
        _ => true,
    };
    let number = |text: &Option<String>| text.as_deref().and_then(|t| t.trim().parse::<f64>().ok());
    let level_ok = number(level).is_none_or(|max| v.level.is_none_or(|l| l <= max));
    let depth_ok = number(depth).is_none_or(|max| v.bit_depth.is_none_or(|d| d as f64 <= max));
    let deinterlaced =
        o.de_interlace == Some(true) || deinterlace.as_deref().is_some_and(|d| d.eq_ignore_ascii_case("true"));
    profile_ok && level_ok && depth_ok && !(v.is_interlaced == Some(true) && deinterlaced)
}

pub(crate) fn shift(codecs: &mut [String], moved: impl Fn(&str) -> bool) {
    if codecs.len() < 2 || codecs.iter().all(|c| moved(c)) {
        return;
    }
    while moved(&codecs[0]) {
        codecs.rotate_left(1);
    }
}

pub fn text(stream: &MediaStream) -> bool {
    TEXT_SUBTITLE_CODECS.contains(&stream.codec.as_deref().unwrap_or_default())
}

#[cfg(test)]
mod tests {
    #[test]
    fn hdr_is_copied_only_to_a_client_showing_its_range() {
        let v = super::MediaStream {
            kind: "Video".into(),
            codec: Some("hevc".into()),
            bit_depth: Some(10),
            color_transfer: Some("smpte2084".into()),
            ..Default::default()
        };
        let asked = |r: Option<&str>| super::Output {
            hevc_range_type: r.map(String::from),
            ..Default::default()
        };
        assert!(super::shows_range(&asked(Some("SDR,HDR10,HLG")), &v));
        assert!(!super::shows_range(&asked(Some("SDR")), &v));
        assert!(super::shows_range(&asked(None), &v));
        let plus = super::MediaStream {
            hdr10_plus_present_flag: Some(true),
            ..v
        };
        assert!(
            super::shows_range(&asked(Some("SDR,HDR10")), &plus),
            "HDR10+ plays as HDR10"
        );
    }

    #[test]
    fn a_source_beyond_the_asked_codec_limits_is_encoded() {
        let high10 = super::MediaStream {
            codec: Some("h264".into()),
            profile: Some("High 10".into()),
            level: Some(51.0),
            bit_depth: Some(10),
            ..Default::default()
        };
        let asked = |profile: &str, level: &str| super::Output {
            h264_profile: Some(profile.into()),
            h264_level: Some(level.into()),
            ..Default::default()
        };
        assert!(!super::within_codec_limits(&asked("high,main,baseline", "52"), &high10));
        assert!(super::within_codec_limits(&asked("high,main,high10", "52"), &high10));
        assert!(!super::within_codec_limits(&asked("high 10", "42"), &high10));
        assert!(super::within_codec_limits(&super::Output::default(), &high10));
        let interlaced = super::MediaStream {
            is_interlaced: Some(true),
            ..high10
        };
        let deinterlace = super::Output {
            h264_deinterlace: Some("true".into()),
            ..Default::default()
        };
        assert!(!super::within_codec_limits(&deinterlace, &interlaced));
    }

    #[test]
    fn codecs_the_server_may_not_encode_go_last() {
        let mut codecs: Vec<String> = ["hevc", "av1", "h264"].map(String::from).into();
        super::shift(&mut codecs, |c| c == "hevc" || c == "av1");
        assert_eq!(codecs, ["h264", "hevc", "av1"]);
        let mut only = vec!["hevc".to_owned()];
        super::shift(&mut only, |c| c == "hevc");
        assert_eq!(only, ["hevc"]);
    }
}
