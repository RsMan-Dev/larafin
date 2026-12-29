//! The master playlist's construction: the lines of the variants, the subtitle group and the ladder's rungs.

use super::codecs::{dovi_codec, hdr, yes};
use super::query::Query;
use super::size::resize;
use super::variant::Variant;
use crate::hls::{Output, plan_view, text, video_bitrate};
use crate::translate::ladder;
use larafin_db::{Item, video_color_range};
use larafin_link::Links;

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
    let links = laravel::resolve::<Links>().await?;
    // The ladder is bounded by the device's own max, which a restart keeps in the cache (`Links::prepare`).
    if let Some(device) = output.device_id.as_deref() {
        links.prepare(device).await;
    }
    Ok(build(
        &links,
        item,
        output,
        Caller { raw: query, token, culture, remote },
        &crate::hardware::options().await?,
    ))
}

/// What the client asked of the playlist beyond the item and its output: its query string, the token that signs the
/// subtitle playlists, its culture, and whether it is remote.
struct Caller<'a> {
    raw: &'a str,
    token: &'a str,
    culture: &'a str,
    remote: bool,
}

fn build(links: &Links, item: &Item, o: &Output, caller: Caller<'_>, options: &crate::hardware::Options) -> String {
    let Caller { raw, token, culture, remote } = caller;
    let plan = plan_view(links, item, o, options);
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
        // An fMP4 run starts its media one second late (`live`, `args::copy_run`; 90 kHz clock). In
        // MPEG-TS a copy starts at 1.4 s, the muxer's own delay, and an encoded run at 10 s.
        let mpegts = match (plan.fmp4, plan.copy_video) {
            (true, _) => 90_000,
            (false, true) => 126_000,
            (false, false) => 900_000,
        };
        lines.extend(subtitles.iter().map(|s| {
            let index = s.index.unwrap_or_default();
            format!(
                "#EXT-X-MEDIA:TYPE=SUBTITLES,GROUP-ID=\"subs\",NAME=\"{}\",DEFAULT={},FORCED={},AUTOSELECT=YES,URI=\"{source}/Subtitles/{index}/subtitles.m3u8?SegmentLength=30&ApiKey={token}&VttTimestampMapMpegts={mpegts}\",LANGUAGE=\"{}\"",
                larafin_item_resources::from_model(s, culture).display_title,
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
