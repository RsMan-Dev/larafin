//! Jellyfin's `DynamicHlsHelper.GetMasterHlsPlaylist`: the variants a client picks from, each pointing to `main.m3u8`.

use super::{Output, Plan, hardware, ladder, network, plan_view, text, video_bitrate};
use crate::jellyfin::resources::MediaStreamJson;
use crate::models::video_color_range;
use crate::models::{Item, MediaStream};

/// The master playlist for `query`, the client's query string as sent; `token` signs the subtitle playlists, and a
/// `remote` client may get lower bitrate variants.
pub async fn master_playlist(
    item: &Item,
    output: &Output,
    query: &str,
    token: &str,
    culture: &str,
    remote: bool,
) -> laravel::Result<String> {
    // The ladder is bounded by the device's own max, which a restart keeps in the cache (`network::prepare`).
    if let Some(device) = output.device_id.as_deref() {
        network::prepare(device).await;
    }
    Ok(build(
        item,
        output,
        query,
        &hardware::options().await?,
        token,
        culture,
        remote,
    ))
}

fn build(
    item: &Item,
    o: &Output,
    raw: &str,
    options: &hardware::Options,
    token: &str,
    culture: &str,
    remote: bool,
) -> String {
    let plan = plan_view(item, o, options);
    let streams = item.media_data().map_or(&[][..], |m| m.streams.as_slice());
    let video = streams.iter().find(|s| s.kind == "Video");
    let mut query = Query::parse(raw);
    if plan.audio.is_some() {
        let out = if plan.audio_codec.is_none() {
            "copy"
        } else {
            plan.audio_out.as_str()
        };
        if !query
            .get("AudioCodec")
            .is_some_and(|asked| asked.eq_ignore_ascii_case(out))
        {
            query.set("AudioCodec", out);
        }
    }
    let bitrate = plan.audio_param
        + o.video_bit_rate
            .map_or(0, |asked| video_bitrate(asked, video, plan.hevc));
    let method = o.subtitle_method.as_deref().unwrap_or_default();
    let subtitles: Vec<_> = streams.iter().filter(|s| s.kind == "Subtitle" && text(s)).collect();
    let group = !subtitles.is_empty()
        && (method.eq_ignore_ascii_case("hls") || o.enable_subtitles_in_manifest == Some(true))
        && plan.burn.is_none();
    let mut lines = vec!["#EXTM3U".to_owned()];
    if group {
        let selected = o.subtitle_stream_index.filter(|_| method.eq_ignore_ascii_case("hls"));
        let source = query
            .get("MediaSourceId")
            .unwrap_or_else(|| item.id.simple().to_string());
        // An fMP4 copy run starts its media one second late (`args::copy_run`, 90 kHz clock); an encoded one starts at 0. In
        // MPEG-TS a copy starts at 1.4 s, the muxer's own delay, and an encoded run at 10 s.
        let mpegts = match (plan.fmp4, plan.copy_video) {
            (true, true) => 90_000,
            (true, false) => 0,
            (false, true) => 126_000,
            (false, false) => 900_000,
        };
        lines.extend(subtitles.iter().map(|s| {
            let index = s.index.unwrap_or_default();
            format!(
                "#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID=\"subs\",NAME=\"{}\",DEFAULT={},FORCED={},AUTOSELECT=YES,URI=\"{source}/Subtitles/{index}/subtitles.m3u8?SegmentLength=30&ApiKey={token}&VttTimestampMapMpegts={mpegts}\",LANGUAGE=\"{}\"",
                MediaStreamJson::new(s, culture).display_title,
                yes(selected == s.index),
                yes(s.is_forced),
                s.language.as_deref().unwrap_or("Unknown"),
            )
        }));
    }
    // The server picks the rate of each segment, whatever the variant: they all announce the lowest one, so that the player's
    // own adaptation has nothing to choose and stays on its variant.
    let steps = if plan.copy_video { Vec::new() } else { ladder(item, o, options) };
    let bitrate = steps.iter().map(|(rate, _)| *rate).min().unwrap_or(bitrate);
    let variant = Variant {
        plan: &plan,
        o,
        query: &query,
        video,
        bitrate,
        group,
        size: None,
    };
    let out = match video.and_then(|v| v.codec.as_deref()) {
        Some(source) if plan.copy_video => source,
        _ if plan.hevc => "hevc",
        _ => "h264",
    };
    if let Some(v) = video.filter(|v| plan.copy_video && video_color_range(v).1 == "DOVI") {
        let codec = v.codec.as_deref().unwrap_or_default();
        let asked = query
            .get("VideoRangeType")
            .or_else(|| query.get(&format!("{codec}-rangetype")))
            .unwrap_or_default();
        if let (Some(profile), Some(level), true) = (
            v.dv_profile,
            v.dv_level,
            asked.split(['|', ',']).any(|r| r.eq_ignore_ascii_case("DOVI")),
        ) {
            // `AppendDoviPlaylist`: the dvh1/dav1 entrance first, for a base layer no other codec string describes.
            lines.push(variant.entry(true, out, None, &query.url(), Some(dovi_codec(profile, level, out))));
        }
    }
    lines.push(variant.line(plan.copy_video, out, None, &query.url()));
    // A device opens its decoder at the sizes the master announces, and fails on a larger one that comes mid-stream: every
    // size the ABR can reach is a variant of its own. Each URL carries its rung's index, so that the variants stay distinct.
    if !plan.copy_video {
        let current = video
            .and_then(|v| v.width.zip(v.height))
            .map(|(w, h)| resize(w, h, plan.width.unwrap_or(0), plan.height.unwrap_or(0)));
        for (rung, (_, size)) in steps
            .iter()
            .enumerate()
            .filter(|(_, (_, size))| Some(*size) != current)
        {
            let mut step = query.clone();
            step.set("Rung", &rung.to_string());
            lines.push(
                Variant {
                    size: Some(*size),
                    ..variant
                }
                .line(false, out, None, &step.url()),
            );
        }
    }
    if let Some(v) = video.filter(|_| plan.copy_video) {
        let source = v.codec.as_deref().unwrap_or_default();
        if hdr(v) {
            // The SDR entrances, encoded; Jellyfin keeps changing one query for all of them.
            let mut sdr = query.clone();
            for (codec, allowed) in [
                ("av1", options.allow_av1_encoding),
                ("hevc", options.allow_hevc_encoding),
            ] {
                if allowed && source == codec {
                    sdr.set("VideoCodec", codec);
                    sdr.set(&format!("{codec}-profile"), "main");
                    sdr.set("AllowVideoStreamCopy", "false");
                    lines.push(variant.line(false, codec, None, &sdr.url()));
                }
            }
            sdr.set("VideoCodec", "h264");
            sdr.set("AllowVideoStreamCopy", "false");
            lines.push(variant.line(false, "h264", None, &sdr.url()));
        } else if source == "hevc" && v.level.is_some_and(|l| l > 150.0) {
            lines.push(variant.line(true, source, Some(150), &query.url()));
        }
    }
    // `EnableAdaptiveBitrateStreaming`: two lower rates, for an encoded video and audio outside the local network.
    if let Some(asked) = o.video_bit_rate.filter(|_| {
        remote
            && steps.is_empty()
            && o.enable_adaptive_bitrate_streaming == Some(true)
            && !plan.copy_video
            && plan.audio_codec.is_some()
            && video.is_some()
    }) {
        let mut lower = query.clone();
        let step = match bitrate {
            10_000_000.. => 2_000_000,
            5_000_000.. => 1_500_000,
            3_000_000.. => 1_000_000,
            2_000_000.. => 500_000,
            1_000_000.. => 300_000,
            600_000.. => 200_000,
            400_000.. => 100_000,
            _ => 50_000,
        };
        for step in [step, step * 2] {
            lower.set("VideoBitrate", &(asked - step).to_string());
            lines.push(
                Variant {
                    bitrate: bitrate - step,
                    ..variant
                }
                .line(false, out, None, &lower.url()),
            );
        }
    }
    // shortcut: no EnableTrickplay image playlists, until a client reads EXT-X-IMAGE-STREAM-INF.
    lines.join("\n") + "\n"
}

struct Variant<'a> {
    plan: &'a Plan,
    o: &'a Output,
    query: &'a Query,
    video: Option<&'a MediaStream>,
    bitrate: i64,
    group: bool,
    /// The picture announced for a `ladder` rung; None announces the current one.
    size: Option<(i64, i64)>,
}

impl Variant<'_> {
    /// `AppendPlaylist`: one `EXT-X-STREAM-INF` and its URL; `copy` and `codec` say how the video leaves.
    fn line(&self, copy: bool, codec: &str, level: Option<i64>, url: &str) -> String {
        self.entry(copy, codec, level, url, None)
    }

    /// `line`, with `dovi` the Dolby Vision codec string that replaces the video one.
    fn entry(&self, copy: bool, codec: &str, level: Option<i64>, url: &str, dovi: Option<String>) -> String {
        let mut line = format!("#EXT-X-STREAM-INF:BANDWIDTH={0},AVERAGE-BANDWIDTH={0}", self.bitrate);
        let ranges = self.video.map(video_color_range);
        if let (Some(v), Some((range, kind))) = (self.video, ranges) {
            let hlg = matches!(kind, "HLG" | "DOVIWithHLG")
                || kind == "DOVIInvalid" && v.color_transfer.as_deref() == Some("arib-std-b67");
            line += match (copy, range) {
                (true, "HDR") if hlg => ",VIDEO-RANGE=HLG",
                (true, "HDR") => ",VIDEO-RANGE=PQ",
                _ => ",VIDEO-RANGE=SDR",
            };
        }
        // The picture announced: the current one, or the rung's size a `ladder` variant carries; an encoded one as ffmpeg makes it.
        let size = self.video.and_then(|v| v.width.zip(v.height)).map(|(w, h)| {
            let size = self
                .size
                .unwrap_or_else(|| resize(w, h, self.plan.width.unwrap_or(0), self.plan.height.unwrap_or(0)));
            if copy || self.plan.exact { size } else { scaled((w, h), size) }
        });
        let video = self
            .video
            .map(|v| video_codecs(self.query, v, copy, codec, level, size))
            .unwrap_or_default();
        let audio = self
            .plan
            .audio
            .as_ref()
            .map(|a| self.audio_codecs(a))
            .unwrap_or_default();
        let codecs = [dovi.unwrap_or_else(|| video.clone()), audio]
            .into_iter()
            .filter(|c| !c.is_empty())
            .collect::<Vec<_>>()
            .join(",");
        if codecs.len() > 1 {
            line += &format!(",CODECS=\"{codecs}\"");
        }
        if let (Some(v), Some((_, kind)), true) = (self.video, ranges, copy) {
            // `AppendPlaylistSupplementalCodecsField`; shortcut: larafin never strips dynamic metadata, so no removal plan.
            let dv = match kind {
                "DOVIWithHDR10" | "DOVIWithHDR10Plus" => "db1p",
                "DOVIWithHLG" => "db4h",
                _ => "",
            };
            if kind.starts_with("DOVI") {
                if let (Some(profile), Some(level), false) = (v.dv_profile, v.dv_level, dv.is_empty()) {
                    line += &format!(",SUPPLEMENTAL-CODECS=\"{}/{dv}\"", dovi_codec(profile, level, codec));
                }
            } else if kind == "HDR10Plus" && !video.is_empty() {
                line += &format!(",SUPPLEMENTAL-CODECS=\"{video}/cdm4\"");
            }
        }
        if let Some((w, h)) = size {
            line += &format!(",RESOLUTION={w}x{h}");
        }
        if let Some(v) = self.video {
            let reference = v.average_frame_rate.filter(|r| *r < 1000.0).or(v.real_frame_rate);
            let target = if copy {
                reference
            } else {
                self.o.max_framerate.or(self.o.framerate)
            };
            if let Some(fps) = target.or(v.real_frame_rate) {
                line += &format!(",FRAME-RATE={}", (fps * 1000.0).round_ties_even() / 1000.0);
            }
        }
        if self.group {
            line += ",SUBTITLES=\"subs\"";
        }
        format!("{line}\n{url}")
    }

    /// `GetPlaylistAudioCodecs` for the codec that leaves.
    fn audio_codecs(&self, a: &MediaStream) -> String {
        let copy = self.plan.audio_codec.is_none();
        match self.plan.audio_out.as_str() {
            "aac" => {
                let profile = if copy {
                    a.profile.clone()
                } else {
                    requested_profile(self.query, "aac")
                };
                if profile.is_some_and(|p| p.eq_ignore_ascii_case("he-aac")) {
                    "mp4a.40.5"
                } else {
                    "mp4a.40.2"
                }
            }
            "mp3" => "mp4a.40.34",
            "ac3" => "ac-3",
            "eac3" => "ec-3",
            "flac" => "fLaC",
            "alac" => "alac",
            "opus" => "Opus",
            "truehd" => "mlpa",
            "dts" => "dtsc",
            _ => "",
        }
        .to_owned()
    }
}

/// `GetRequestedProfiles(codec).FirstOrDefault()`.
fn requested_profile(query: &Query, codec: &str) -> Option<String> {
    let list = query
        .get("Profile")
        .or_else(|| query.get(&format!("{codec}-profile")))?;
    list.split(['|', ',']).find(|p| !p.is_empty()).map(str::to_owned)
}

/// `GetPlaylistVideoCodecs`, with the level `GetOutputVideoCodecLevel` gives. An encoded picture announced `size` past 1080p
/// takes at least the level its frame size needs (H.264 5.1, HEVC 5), a higher level asked stays.
fn video_codecs(query: &Query, v: &MediaStream, copy: bool, codec: &str, level: Option<i64>, size: Option<(i64, i64)>) -> String {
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
            // H.264 4.1 and HEVC 4 hold 2 228 224 pixels a frame: a larger picture needs the level that holds it.
            let floor = size.filter(|(w, h)| w * h > 2_228_224).and(match codec {
                "hevc" | "h265" => Some(150),
                "h264" => Some(51),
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

fn yes(on: bool) -> &'static str {
    if on { "YES" } else { "NO" }
}

fn hdr(v: &MediaStream) -> bool {
    video_color_range(v).0 == "HDR"
}

/// `HlsCodecStringHelpers.GetDoviString`: "dvh1.08.06", or "dav1.10.06" for AV1.
fn dovi_codec(profile: i64, level: i64, codec: &str) -> String {
    format!(
        "{}.{profile:02}.{level:02}",
        if codec.eq_ignore_ascii_case("av1") {
            "dav1"
        } else {
            "dvh1"
        }
    )
}

/// `DrawingUtils.Resize` with only the maximum sides, as larafin reads no `Width` nor `Height`.
fn resize(width: i64, height: i64, max_width: i64, max_height: i64) -> (i64, i64) {
    let (mut w, mut h) = (width as f64, height as f64);
    if max_height > 0 && (max_height as f64) < h {
        w = (max_height as f64 / h * w).round_ties_even();
        h = max_height as f64;
    }
    if max_width > 0 && (max_width as f64) < w {
        h = (max_width as f64 / w * h).round_ties_even();
        w = max_width as f64;
    }
    (w as i64, h as i64)
}

/// The picture ffmpeg's scale makes of `source` in the box `(w, h)`, with `force_original_aspect_ratio=decrease` and
/// `force_divisible_by=2`: the side the aspect gives is rounded to the nearest even number, the box's own down to one.
fn scaled(source: (i64, i64), (w, h): (i64, i64)) -> (i64, i64) {
    let rescale = |a: i64, b: i64, c: i64| (a * b + c) / (2 * c).max(1) * 2;
    let (fit_w, fit_h) = (rescale(h, source.0, source.1), rescale(w, source.1, source.0));
    (w.min(fit_w) & !1, h.min(fit_h) & !1)
}

/// The query's pairs as sent, without `StartTimeTicks`, which only the first segment needs.
#[derive(Clone)]
struct Query(Vec<(String, String)>);

impl Query {
    fn parse(raw: &str) -> Self {
        let pairs = raw
            .split('&')
            .filter(|p| !p.is_empty())
            .map(|p| p.split_once('=').unwrap_or((p, "")));
        Self(
            pairs
                .filter(|(k, _)| !k.eq_ignore_ascii_case("StartTimeTicks"))
                .map(|(k, v)| (k.to_owned(), v.to_owned()))
                .collect(),
        )
    }

    fn get(&self, key: &str) -> Option<String> {
        self.0
            .iter()
            .find(|(k, _)| decode(k).eq_ignore_ascii_case(key))
            .map(|(_, v)| decode(v))
            .filter(|v| !v.is_empty())
    }

    fn set(&mut self, key: &str, value: &str) {
        match self.0.iter_mut().find(|(k, _)| decode(k).eq_ignore_ascii_case(key)) {
            Some(pair) => pair.1 = value.to_owned(),
            None => self.0.push((key.to_owned(), value.to_owned())),
        }
    }

    fn url(&self) -> String {
        let pairs: Vec<_> = self.0.iter().map(|(k, v)| format!("{k}={v}")).collect();
        format!("main.m3u8?{}", pairs.join("&"))
    }
}

/// Form decoding: `+` is a space and `%XX` a byte.
fn decode(s: &str) -> String {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let hex = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok());
        let (byte, width) = match (s.as_bytes()[i], hex) {
            (b'%', Some(byte)) => (byte, 3),
            (b'+', _) => (b' ', 1),
            (b, _) => (b, 1),
        };
        out.push(byte);
        i += width;
    }
    String::from_utf8_lossy(&out).into_owned()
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

    #[test]
    fn scaled_sizes_are_ffmpegs() {
        // Measured with ffmpeg 7.1.
        assert_eq!(scaled((3840, 1636), (2560, 1091)), (2560, 1090));
        assert_eq!(scaled((3840, 1636), (426, 181)), (424, 180));
        assert_eq!(scaled((3840, 2160), (854, 480)), (854, 480));
        assert_eq!(scaled((1920, 804), (426, 178)), (426, 178));
    }

    #[test]
    fn resize_keeps_the_aspect_within_the_maximum() {
        assert_eq!(resize(1920, 1080, 1280, 0), (1280, 720));
        assert_eq!(resize(1920, 800, 0, 0), (1920, 800));
    }
}
