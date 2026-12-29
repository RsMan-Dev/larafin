//! ffprobe's output and the `media` Jellyfin's probe makes of it.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::Path;
use std::str::FromStr;

use laravel::container::singleton;
use laravel::prelude::*;
use laravel::process::Process;
use serde::Deserialize;

use larafin_db::{Chapter, Media, MediaStream};

/// The ffprobe JSON of a file: format, streams, chapters and the first frame of a video, as far as the scan reads it.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Probe {
    streams: Vec<ProbeStream>,
    pub format: Format,
    chapters: Vec<ProbeChapter>,
    frames: Vec<Frame>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct Format {
    duration: Option<String>,
    bit_rate: Option<String>,
    format_name: Option<String>,
    tags: HashMap<String, String>,
}

impl Format {
    /// A container tag by name, whatever its case, trimmed; None when absent or blank.
    pub fn tag(&self, key: &str) -> Option<String> {
        let (_, value) = self.tags.iter().find(|(k, _)| k.eq_ignore_ascii_case(key))?;
        Some(value.trim().to_owned()).filter(|v| !v.is_empty())
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(crate) struct ProbeStream {
    index: Option<i64>,
    codec_type: Option<String>,
    codec_name: Option<String>,
    codec_tag_string: Option<String>,
    profile: Option<String>,
    width: Option<i64>,
    height: Option<i64>,
    channels: Option<i64>,
    channel_layout: Option<String>,
    sample_rate: Option<String>,
    bit_rate: Option<String>,
    r_frame_rate: Option<String>,
    avg_frame_rate: Option<String>,
    pix_fmt: Option<String>,
    level: Option<f64>,
    field_order: Option<String>,
    color_primaries: Option<String>,
    color_space: Option<String>,
    color_transfer: Option<String>,
    bits_per_raw_sample: Option<String>,
    bits_per_sample: Option<i64>,
    display_aspect_ratio: Option<String>,
    refs: Option<i64>,
    is_avc: Option<String>,
    sample_aspect_ratio: Option<String>,
    time_base: Option<String>,
    disposition: HashMap<String, i64>,
    tags: HashMap<String, String>,
    side_data_list: Vec<SideData>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(crate) struct SideData {
    side_data_type: Option<String>,
    dv_version_major: Option<i64>,
    dv_version_minor: Option<i64>,
    dv_profile: Option<i64>,
    dv_level: Option<i64>,
    rpu_present_flag: Option<i64>,
    el_present_flag: Option<i64>,
    bl_present_flag: Option<i64>,
    dv_bl_signal_compatibility_id: Option<i64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(crate) struct Frame {
    stream_index: Option<i64>,
    side_data_list: Vec<SideData>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(crate) struct ProbeChapter {
    start_time: Option<String>,
    tags: HashMap<String, String>,
}

/// Whether ffprobe takes `-only_first_vframe`, asked once and kept for the rest of the run.
struct FirstVframe(tokio::sync::OnceCell<bool>);

#[singleton]
async fn first_vframe() -> laravel::Result<FirstVframe> {
    Ok(FirstVframe(tokio::sync::OnceCell::new()))
}

/// Runs ffprobe on a file, and for a video asks for the first frame when the prober can stop there
/// (jellyfin-ffmpeg's `-only_first_vframe`), as Jellyfin reads HDR10+ from it.
pub async fn probe(ffprobe: &str, file: &Path, video: bool) -> laravel::Result<Probe> {
    let first_vframe = laravel::resolve::<FirstVframe>().await?;
    let mut flags = vec!["-v", "error", "-print_format", "json", "-show_format", "-show_streams", "-show_chapters"];
    let check = || async {
        let args = [ffprobe, "-loglevel", "quiet", "-f", "lavfi", "-i", "nullsrc=s=1x1:d=1", "-only_first_vframe"];
        Process::new(args.map(OsStr::new).to_vec()).timeout(30.seconds()).run().await.is_ok_and(|r| r.successful())
    };
    if video && *first_vframe.0.get_or_init(check).await {
        flags.extend(["-show_frames", "-only_first_vframe"]);
    } else if video {
        // A stock ffprobe opens the decoder, and so reports `refs` (RefFrames), only once frames are requested.
        flags.extend(["-show_frames", "-read_intervals", "%+#1"]);
    }
    let args: Vec<&OsStr> = std::iter::once(ffprobe).chain(flags).chain(larafin_disc::opening(file).iter().copied()).map(OsStr::new).chain([file.as_os_str()]).collect();
    let result = Process::new(args).timeout(2.minutes()).run().await?.ensure_successful()?;
    Ok(serde_json::from_slice(result.output_bytes())?)
}

impl Probe {
    /// Whether the file is audio only: no video track but cover art.
    fn audio_file(&self) -> bool {
        !self.streams.iter().any(|s| s.codec_type.as_deref() == Some("video") && s.disposition.get("attached_pic") != Some(&1))
    }
}

/// The `media` of a file (container, streams, chapters) and its runtime in seconds.
pub fn media_from_probe(probe: &Probe, container: &str) -> (Media, Option<i32>) {
    let audio_file = probe.audio_file();
    let mut streams: Vec<MediaStream> = probe.streams.iter().map(|s| stream(s, audio_file)).collect();
    for frame in &probe.frames {
        if side_data(&frame.side_data_list, "HDR Dynamic Metadata SMPTE2094-40 (HDR10+)").is_some() {
            let index = frame.stream_index;
            streams.iter_mut().filter(|s| s.index == index).for_each(|s| s.hdr10_plus_present_flag = Some(true));
        }
    }
    let chapters = probe.chapters.iter()
        .map(|c| Chapter { start_seconds: text::<f64>(&c.start_time).unwrap_or_default(), name: c.tags.get("title").cloned(), ..Default::default() })
        .collect();
    let duration = text::<f64>(&probe.format.duration);
    let runtime = duration.map(|d| d.round() as i32);
    let format = normalize_format(probe.format.format_name.as_deref().unwrap_or_default(), &streams);
    let mut media = Media { container: Some(container.to_owned()), format, streams, chapters, duration_ticks: duration.map(|d| (d * 1e7).round() as i64), ..Default::default() };
    fill_bitrates(probe, &mut media);
    (media, runtime)
}

/// Jellyfin's `NormalizeFormat`: ffprobe's format name with mpegvideo, mpegts and matroska renamed, and webm kept
/// only when every track is one WebM holds.
pub(crate) fn normalize_format(format: &str, streams: &[MediaStream]) -> Option<String> {
    let webm = streams.iter().filter(|s| s.file_name.is_none()).all(|s| match (s.kind.as_str(), s.codec.as_deref().unwrap_or_default()) {
        ("Video", codec) => ["av1", "vp8", "vp9"].contains(&codec),
        ("Audio", codec) => ["opus", "vorbis"].contains(&codec),
        _ => false,
    });
    let names: Vec<&str> = format.split(',').filter_map(|name| match name.to_ascii_lowercase().as_str() {
        "mpegvideo" => Some("mpeg"),
        "mpegts" => Some("ts"),
        "matroska" => Some("mkv"),
        "webm" => webm.then_some("webm"),
        _ => Some(name),
    }).collect();
    Some(names.join(",")).filter(|n| !n.is_empty())
}

/// Jellyfin's `ProbeResultNormalizer`: missing track bitrates estimated, then the container's, else the tracks' sum.
pub(crate) fn fill_bitrates(probe: &Probe, media: &mut Media) {
    let format = text::<i32>(&probe.format.bit_rate).map(i64::from);
    let audio_file = probe.audio_file();
    let streams = &mut media.streams;
    for s in streams.iter_mut().filter(|s| s.kind == "Audio" && s.bit_rate.is_none()) {
        s.bit_rate = if audio_file { format } else { estimated_audio_bitrate(s) };
    }
    let videos: Vec<usize> = (0..streams.len()).filter(|&i| streams[i].kind == "Video").collect();
    if let (Some(total), false, [video]) = (format, audio_file, videos.as_slice()) {
        let others = || streams.iter().filter(|s| s.kind != "Video" && !s.is_external);
        if streams[*video].bit_rate.is_none() && others().filter(|s| s.kind == "Audio").all(|s| s.bit_rate.is_some()) {
            let rest = total - others().filter_map(|s| s.bit_rate).sum::<i64>();
            streams[*video].bit_rate = (rest > 0).then_some(rest);
        }
    }
    media.bitrate = format.or_else(|| Some(streams.iter().filter(|s| !s.is_external).filter_map(|s| s.bit_rate).sum()).filter(|&b| b > 0));
}

/// Jellyfin's `GetEstimatedAudioBitrate`: a typical bitrate for an audio track ffprobe gave none for.
pub(crate) fn estimated_audio_bitrate(s: &MediaStream) -> Option<i64> {
    let channels = s.channels.filter(|&c| c >= 1)?;
    let multi = channels > 2;
    let pick = |many: i64, few: i64| Some(if multi { many } else { few });
    match s.codec.as_deref()?.to_lowercase().as_str() {
        "aac" | "mp3" | "mp2" => pick(320_000, 192_000),
        "ac3" | "eac3" => pick(640_000, 192_000),
        "dts" | "dca" if s.profile.as_deref().is_some_and(|p| p.to_lowercase().contains("hd ma")) => Some(channels * 700_000),
        "dts" | "dca" => pick(1_509_000, 768_000),
        "opus" => pick(256_000, 128_000),
        "vorbis" => pick(320_000, 160_000),
        "wmav1" | "wmav2" | "wmapro" => pick(384_000, 192_000),
        "flac" | "alac" => Some(channels * 480_000),
        "truehd" | "mlp" => Some(channels * 700_000),
        _ => None,
    }
}

/// A track's bitrate: ffprobe's, else for audio and video the Matroska `BPS` tag, else `NUMBER_OF_BYTES` over `DURATION`.
pub(crate) fn stream_bitrate(s: &ProbeStream) -> Option<i64> {
    let tag = |name: &str| s.tags.get(&format!("{name}-eng")).or(s.tags.get(name)).cloned();
    let from_tags = || {
        let bps = tag("BPS").and_then(|b| b.parse::<i64>().ok()).filter(|&b| b > 0);
        bps.or_else(|| {
            let seconds = tag("DURATION")?.split(':').try_fold(0.0, |acc, part| part.parse::<f64>().ok().map(|n| acc * 60.0 + n))?;
            let bytes = tag("NUMBER_OF_BYTES")?.parse::<i64>().ok()?;
            Some((bytes as f64 * 8.0 / seconds) as i64).filter(|&b| seconds >= 1.0 && b > 0)
        })
    };
    text::<i64>(&s.bit_rate).filter(|&b| b > 0).or_else(|| matches!(s.codec_type.as_deref(), Some("audio" | "video")).then(from_tags).flatten())
}

pub(crate) fn side_data<'a>(list: &'a [SideData], kind: &str) -> Option<&'a SideData> {
    list.iter().find(|d| d.side_data_type.as_deref().is_some_and(|t| t.eq_ignore_ascii_case(kind)))
}

/// A track as Jellyfin types it: a picture in a video track (cover art, a tag-less MJPEG) is an embedded image.
pub(crate) fn stream(s: &ProbeStream, audio_file: bool) -> MediaStream {
    let picture = audio_file || matches!(s.codec_name.as_deref(), Some("bmp" | "gif" | "png" | "webp"))
        || (s.codec_name.as_deref() == Some("mjpeg") && s.codec_tag_string.as_deref().is_none_or(|t| t.trim().is_empty() || t.contains("[0]")));
    let kind = match s.codec_type.as_deref() {
        Some("video") if picture => "EmbeddedImage",
        Some("video") => "Video",
        Some("audio") => "Audio",
        Some("subtitle") => "Subtitle",
        Some("attachment") => "EmbeddedImage",
        _ => "Data",
    };
    let flag = |name: &str| s.disposition.get(name) == Some(&1);
    let record = side_data(&s.side_data_list, "DOVI configuration record");
    let dovi = |field: fn(&SideData) -> Option<i64>| record.and_then(field);
    let tag = |name: &str| s.tags.get(name).cloned();
    MediaStream {
        index: s.index,
        kind: kind.to_owned(),
        codec: match s.codec_name.as_deref() {
            Some("hdmv_pgs_subtitle") => Some("PGSSUB".to_owned()),
            Some("dvd_subtitle") => Some("DVDSUB".to_owned()),
            codec => codec.map(str::to_owned),
        },
        language: tag("language"),
        title: tag("title"),
        file_name: tag("filename"),
        mime_type: tag("mimetype"),
        is_default: flag("default"),
        is_forced: flag("forced"),
        is_original: flag("original"),
        is_external: false,
        is_hearing_impaired: Some(flag("hearing_impaired")),
        uploaded: false,
        channels: s.channels,
        channel_layout: s.channel_layout.as_deref().map(|l| l.split('(').next().unwrap_or(l).to_owned()),
        bit_rate: stream_bitrate(s),
        bit_depth: bit_depth(s, kind),
        sample_rate: text(&s.sample_rate),
        width: s.width,
        height: s.height,
        average_frame_rate: rate(&s.avg_frame_rate),
        real_frame_rate: rate(&s.r_frame_rate),
        profile: s.profile.clone(),
        level: s.level,
        pixel_format: s.pix_fmt.clone(),
        color_primaries: s.color_primaries.clone(),
        color_space: s.color_space.clone(),
        color_transfer: s.color_transfer.clone(),
        aspect_ratio: aspect_ratio(s).filter(|_| kind == "Video"),
        ref_frames: s.refs,
        is_avc: s.is_avc.as_deref().map(|v| v == "true"),
        is_anamorphic: s.sample_aspect_ratio.as_deref().filter(|r| !matches!(*r, "" | "0:1" | "N/A")).map(|r| r != "1:1"),
        time_base: s.time_base.clone(),
        is_interlaced: Some(s.field_order.as_deref().is_some_and(|f| f != "progressive")),
        codec_tag: s.codec_tag_string.clone().filter(|t| !t.contains("[0]")),
        dv_version_major: dovi(|d| d.dv_version_major),
        dv_version_minor: dovi(|d| d.dv_version_minor),
        dv_profile: dovi(|d| d.dv_profile),
        dv_level: dovi(|d| d.dv_level),
        rpu_present_flag: dovi(|d| d.rpu_present_flag),
        el_present_flag: dovi(|d| d.el_present_flag),
        bl_present_flag: dovi(|d| d.bl_present_flag),
        dv_bl_signal_compatibility_id: dovi(|d| d.dv_bl_signal_compatibility_id),
        hdr10_plus_present_flag: None,
        path: None,
    }
}

/// Bits per sample, else from the pixel format (yuv420p10le is 10 bits), as players expect it for video.
pub(crate) fn bit_depth(s: &ProbeStream, kind: &str) -> Option<i64> {
    let samples = text::<i64>(&s.bits_per_raw_sample).or(s.bits_per_sample).filter(|b| *b > 0);
    let pixels = s.pix_fmt.as_deref().filter(|_| kind == "Video").map(|f| if f.contains("12") { 12 } else if f.contains("10") { 10 } else { 8 });
    samples.or(pixels)
}

/// The display ratio named as players show it ("16:9", "2.40:1"), else as ffprobe gives it.
pub(crate) fn aspect_ratio(s: &ProbeStream) -> Option<String> {
    let given = s.display_aspect_ratio.as_deref().filter(|r| !r.starts_with("0:"));
    let (w, h) = given.and_then(|r| r.split_once(':')).and_then(|(w, h)| Some((w.parse::<f64>().ok()?, h.parse::<f64>().ok()?)))
        .or_else(|| Some((s.width? as f64, s.height? as f64)))?;
    let ratio = w / h;
    let named = [(1.7778, 0.03, "16:9"), (1.3333, 0.05, "4:3"), (1.41, 0.01, "1.41:1"), (1.5, 0.01, "1.5:1"), (1.6, 0.01, "1.6:1"), (1.6667, 0.01, "5:3"), (1.85, 0.02, "1.85:1"), (2.35, 0.025, "2.35:1"), (2.4, 0.025, "2.40:1")];
    named.iter().find(|(r, delta, _)| (ratio - r).abs() <= *delta).map(|(_, _, name)| name.to_string()).or_else(|| given.map(str::to_owned))
}

/// A number written as text, as ffprobe writes most values.
pub(crate) fn text<T: FromStr>(v: &Option<String>) -> Option<T> {
    v.as_deref()?.parse().ok()
}

/// A frame rate written "num/den", None when the denominator is 0.
pub(crate) fn rate(v: &Option<String>) -> Option<f64> {
    let (num, den) = v.as_deref()?.split_once('/')?;
    let (num, den): (f64, f64) = (num.parse().ok()?, den.parse().ok()?);
    (den != 0.0).then_some(num / den)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn parsed(v: serde_json::Value) -> Probe {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn probe_becomes_media() {
        let probe = json!({
            "streams": [
                { "index": 0, "codec_type": "video", "codec_name": "hevc", "width": 1920, "height": 1080, "avg_frame_rate": "24000/1001", "disposition": { "default": 1 } },
                { "index": 1, "codec_type": "audio", "codec_name": "eac3", "channels": 6, "tags": { "language": "fre" }, "disposition": { "default": 1, "original": 1 } }
            ],
            "chapters": [{ "start_time": "0.000000", "tags": { "title": "Intro" } }],
            "format": { "duration": "7020.4" }
        });
        let (media, runtime) = media_from_probe(&parsed(probe), "mkv");
        assert_eq!(runtime, Some(7020));
        assert_eq!(media.streams[0].kind, "Video");
        assert_eq!(media.streams[0].codec.as_deref(), Some("hevc"));
        assert!((media.streams[0].average_frame_rate.unwrap() - 23.976).abs() < 0.001);
        assert_eq!(media.streams[1].kind, "Audio");
        assert!(media.streams[1].is_default && media.streams[1].is_original && !media.streams[0].is_original);
        assert_eq!(media.streams[1].language.as_deref(), Some("fre"));
        assert_eq!(media.chapters[0].start_seconds, 0.0);
        assert_eq!(media.chapters[0].name.as_deref(), Some("Intro"));
        assert_eq!(media.bitrate, Some(640_000), "no format bitrate: the sum of the tracks, the eac3 one estimated");
    }

    #[test]
    fn pictures_are_embedded_images_and_layouts_lose_their_variant() {
        let film = json!({ "streams": [
            { "index": 0, "codec_type": "video", "codec_name": "hevc", "codec_tag_string": "[0][0][0][0]" },
            { "index": 1, "codec_type": "audio", "codec_name": "eac3", "channel_layout": "5.1(side)" },
            { "index": 2, "codec_type": "video", "codec_name": "mjpeg", "codec_tag_string": "[0][0][0][0]", "disposition": { "attached_pic": 1 } },
            { "index": 3, "codec_type": "video", "codec_name": "mjpeg", "codec_tag_string": "MJPG" },
        ] });
        let (media, _) = media_from_probe(&parsed(film), "mkv");
        let kinds: Vec<&str> = media.streams.iter().map(|s| s.kind.as_str()).collect();
        assert_eq!(kinds, ["Video", "Audio", "EmbeddedImage", "Video"]);
        assert_eq!(media.streams[1].channel_layout.as_deref(), Some("5.1"));
        let song = json!({ "streams": [{ "codec_type": "audio", "codec_name": "flac" }, { "codec_type": "video", "codec_name": "h264", "disposition": { "attached_pic": 1 } }] });
        assert_eq!(media_from_probe(&parsed(song), "flac").0.streams[1].kind, "EmbeddedImage");
    }

    #[test]
    fn dolby_vision_record_and_hdr10_plus_are_read() {
        let record = json!({ "side_data_type": "DOVI configuration record", "dv_version_major": 1, "dv_version_minor": 0, "dv_profile": 8, "dv_level": 6,
            "rpu_present_flag": 1, "el_present_flag": 0, "bl_present_flag": 1, "dv_bl_signal_compatibility_id": 1 });
        let video = json!({ "index": 0, "codec_type": "video", "codec_name": "hevc", "codec_tag_string": "[0][0][0][0]", "side_data_list": [record] });
        let frame = json!({ "stream_index": 0, "side_data_list": [{ "side_data_type": "HDR Dynamic Metadata SMPTE2094-40 (HDR10+)" }] });
        let (media, _) = media_from_probe(&parsed(json!({ "streams": [video], "frames": [frame] })), "mkv");
        let v = &media.streams[0];
        assert_eq!((v.dv_profile, v.dv_level, v.dv_bl_signal_compatibility_id, v.el_present_flag), (Some(8), Some(6), Some(1), Some(0)));
        assert_eq!((v.codec_tag.as_deref(), v.hdr10_plus_present_flag), (None, Some(true)));
    }

    #[test]
    fn bitrates_are_filled_as_jellyfin_does() {
        let video = json!({ "codec_type": "video", "codec_name": "h264" });
        let eac3 = json!({ "codec_type": "audio", "codec_name": "eac3", "channels": 6 });
        let srt = json!({ "codec_type": "subtitle", "codec_name": "subrip", "tags": { "BPS-eng": "90" } });
        let (media, _) = media_from_probe(&parsed(json!({ "streams": [video, eac3, srt], "format": { "bit_rate": "8000000" } })), "mkv");
        let rates: Vec<_> = media.streams.iter().map(|s| s.bit_rate).collect();
        assert_eq!((media.bitrate, rates), (Some(8_000_000), vec![Some(7_360_000), Some(640_000), None]));
        let tagged = json!({ "codec_type": "video", "tags": { "NUMBER_OF_BYTES-eng": "1000000", "DURATION-eng": "00:00:08.000000000" } });
        let (media, _) = media_from_probe(&parsed(json!({ "streams": [tagged] })), "mkv");
        assert_eq!((media.streams[0].bit_rate, media.bitrate), (Some(1_000_000), Some(1_000_000)));
    }

    #[test]
    fn aspect_ratios_are_named() {
        let ratio = |v: serde_json::Value| super::aspect_ratio(&serde_json::from_value(v).unwrap());
        assert_eq!(ratio(serde_json::json!({ "display_aspect_ratio": "960:409" })).as_deref(), Some("2.35:1"));
        assert_eq!(ratio(serde_json::json!({ "display_aspect_ratio": "0:1", "width": 1920, "height": 1080 })).as_deref(), Some("16:9"));
        assert_eq!(ratio(serde_json::json!({ "display_aspect_ratio": "2:1" })).as_deref(), Some("2:1"));
    }
}
