use laravel::cache;
use laravel::prelude::*;
use laravel::storage;
use larafin_db::Item;
use larafin_link::Links;
use larafin_settings::Transcoding;
use larafin_timing::Timing;
use larafin_turns::turn;

use super::cache::{prune, shape, store_behind};
use super::fmp4::{moof, split};
use super::transcode::transcode;
use crate::hls::{CACHED_SEGMENT_LIMIT, HARDWARE_FAILED, Output, ceiling, cuts, plan, planned, uncapped};
use crate::job::{Jobs, Made};
use crate::live::Runs;
use crate::translate::width_at;

/// The pixels of the largest frame of H.264 level 4.1, which holds 1080p.
pub(crate) const FULL_HD_FRAME: i64 = 2_228_224;

/// The size a stream at `size` has its player open the decoder for: the largest of its `steps`, when that is past 1080p and
/// past `size`. Under it every decoder keeps one mode, and a device that takes no more is told of no more.
fn opening(steps: &[(i64, (i64, i64))], size: Option<(i64, i64)>) -> Option<(i64, i64)> {
    let area = |(w, h): (i64, i64)| w * h;
    let largest = steps.iter().map(|(_, step)| *step).max_by_key(|step| area(*step))?;
    (area(largest) > FULL_HD_FRAME && size.is_some_and(|size| area(size) < area(largest))).then_some(largest)
}

/// Segment `n` of `item` for `output` (-1: the fMP4 header) and its content type, from the cache, else made (`made`); the
/// size served is kept for the device's adaptive bitrate.
pub async fn segment(
    transcoding: &Transcoding,
    item: &Item,
    n: i64,
    output: &Output,
    timing: &mut Timing,
) -> laravel::Result<(Vec<u8>, &'static str)> {
    let links = laravel::resolve::<Links>().await?;
    let jobs = laravel::resolve::<Jobs>().await?;
    let runs = laravel::resolve::<Runs>().await?;
    // A stream ended at its cap (`Links::end`): the player's error makes it start again from PlaybackInfo. 410 is not
    // retried as a passing failure would be.
    if output.play_session_id.as_deref().is_some_and(|session| links.ended(session)) {
        return Err(laravel::abort(410));
    }
    let options = crate::hardware::options().await?;
    timing.mark("options");
    // The device's ABR decides its rung on each segment asked, before the plan takes the limit it sets.
    let device = output.device_id.as_deref().filter(|_| n >= 0);
    if let Some(device) = device {
        links.prepare(device).await;
    }
    let base = planned(item, output, &options);
    if let (Some(device), Some(top)) = (device, ceiling(item, output, &base)) {
        let width = |rate: i64| width_at(output, rate - base.audio_param);
        // A switch restarts the stream unless the plan's segments take the cap in place (`in_place`).
        let owner = crate::job::Owner { device: Some(device.to_owned()), session: output.play_session_id.clone() };
        links.asked(device, n, top, !crate::hls::in_place(item, &base), runs.settling(&owner, n), &width);
    } else if let Some(device) = device {
        // A stream that cannot be lightened where it plays is measured all the same: it starts again before it stalls.
        links.measure(device, n);
    }
    let mut plan = plan(&links, item, output, &options);
    // The client's stored profile is read as a stream starts (once per stream: `client::load` keeps the memory copy).
    if let (Some(device), true) = (output.device_id.as_deref(), n <= 0) {
        larafin_device_profiles::load(device).await?;
    }
    let memory = cache::store("memory")?;
    let source = item
        .media_data()
        .and_then(|m| m.streams.iter().find(|s| s.kind == "Video"));
    // A copy that may turn into an encoding is told how: the two are one stream (`live`).
    if !plan.copy_video || (crate::hls::in_place(item, &plan) && !transcoding.live_encoder.is_empty()) {
        let caps = crate::hardware::caps(&transcoding.ffmpeg).await?;
        timing.mark("caps");
        let failed = memory.has(HARDWARE_FAILED).await?;
        timing.mark("hw_failed");
        plan.video = crate::hardware::Video::choose(&options, &caps, source, plan.hevc, plan.burn.is_some(), failed);
        // An encoder that cannot place its key frames cannot take over a copy's playlist: the copy goes on.
        if plan.keyed && !plan.copy_video && plan.video.gop_only() && transcoding.live_encoder.is_empty() {
            plan = uncapped(item, output, &options);
        }
    }
    if !plan.copy_video && !plan.fmp4 && !plan.hevc {
        plan.opening = opening(&crate::translate::ladder(item, output, &options), plan.width.zip(plan.height));
    }
    let file = item.local_path()?;
    // The plan as chosen names the stream's speed level; `fit` may then lighten the plan that gets the segments.
    let speed_key = format!("{plan:?}");
    crate::speed::fit(item.id, &speed_key, &mut plan).await?;
    timing.mark("speed");
    let served = match plan.copy_video {
        true => item.media_data().and_then(|m| larafin_item_resources::container_bitrate(item, m)),
        false => plan.video_bitrate.map(|v| v + plan.audio_param),
    };
    if let (Some(device), Some(rate), true) = (output.device_id.as_deref(), served, n >= 0) {
        links.serving(device, rate, crate::hls::in_place(item, &plan));
    }
    timing.mark("serving");
    let (ext, mime) = if plan.fmp4 {
        ("mp4", "video/mp4")
    } else {
        ("ts", "video/mp2t")
    };
    let cache = storage::disk("local")?;
    let mut dir = shape(item, &plan, &file).await;
    timing.mark("shape");
    let key = |dir: &str, n: i64| format!("{dir}/{n}.{ext}");
    // Taken on the key asked: a software retry writes elsewhere but holds the same turn.
    let _making = turn(&jobs.making, key(&dir, n)).await;
    timing.mark("turn");
    if options.enable_segment_deletion && n >= 0 {
        let length = plan.segment_ms as f64 / 1000.0;
        prune(&cache, &dir, n, length, options.segment_keep_seconds).await?;
        timing.mark("prune");
    }
    // The cuts are known before the cache is read: the segment's end is the device's reserve, a cached one asked too.
    let cuts = cuts(&transcoding.ffprobe, item, &plan).await?;
    if let (Some(device), Some(cut)) = (device, usize::try_from(n).ok().and_then(|i| cuts.get(i))) {
        links.requested(device, n, cut.start, cut.end);
    }
    if cache.exists(&key(&dir, n)).await? {
        return Ok((
            cache
                .get_with_limit(&key(&dir, n), CACHED_SEGMENT_LIMIT)
                .await?
                .to_vec(),
            mime,
        ));
    }
    cuts.get(usize::try_from(n.max(0)).unwrap_or_default())
        .filter(|_| n >= 0 || plan.fmp4)
        .or_abort(404)?;
    if !plan.copy_video {
        let mut made = transcode(transcoding, &dir, item, &plan, &speed_key, &cuts, n, output, timing, &links).await?;
        // A run stopped below real time: the level it was lightened to is in the cache, and the request asks again with it.
        while matches!(made, Made::Relevel) {
            crate::speed::fit(item.id, &speed_key, &mut plan).await?;
            timing.mark("relevel_speed");
            dir = shape(item, &plan, &file).await;
            timing.mark("relevel_shape");
            made = transcode(transcoding, &dir, item, &plan, &speed_key, &cuts, n, output, timing, &links).await?;
        }
        if let (Made::Failed(error), true) = (&made, plan.video.hardware()) {
            // Not in Jellyfin: after a hardware failure, encode in software for an hour.
            // shortcut: an fMP4 header sent from the hardware encoder is not resent; a player that rejects the mix reloads.
            tracing::warn!(encoder = %plan.video.encoder, error = %error, "hardware encoding failed");
            memory.put(HARDWARE_FAILED, true, 1.hours()).await?;
            timing.mark("hw_failed_put");
            let caps = crate::hardware::caps(&transcoding.ffmpeg).await?;
            timing.mark("caps_fallback");
            plan.video = crate::hardware::Video::choose(
                &crate::hardware::options().await?,
                &caps,
                source,
                plan.hevc,
                plan.burn.is_some(),
                true,
            );
            timing.mark("options_fallback");
            dir = shape(item, &plan, &file).await;
            timing.mark("shape_fallback");
            made = transcode(transcoding, &dir, item, &plan, &speed_key, &cuts, n, output, timing, &links).await?;
        }
        let bytes = match made {
            Made::Segment(bytes) => bytes,
            // Made ahead with an earlier setting: cached as what it is.
            Made::Stored(bytes, stored) => {
                dir = stored;
                bytes
            }
            Made::Failed(error) => return Err(laravel::Error::msg(error)),
            Made::Stopped | Made::Relevel => return Err(laravel::abort(503)),
        };
        // Ours come behind their own header, ffmpeg's apart from it.
        let (header, bytes) = split(plan.fmp4, bytes);
        let mut files = vec![(key(&dir, n), if n < 0 { header.clone().unwrap_or_else(|| bytes.clone()) } else { bytes.clone() })];
        if let (Some(header), true) = (&header, n >= 0) {
            files.push((key(&dir, -1), header.clone()));
        }
        // The bytes are in memory: the cache write and its purge go on behind the answer, in the request's application
        // context. The segment's turn moves into that task, so a second request for it waits, then finds the cache.
        store_behind(files, _making, n);
        timing.mark("write_background");
        return Ok((if n < 0 { header.unwrap_or(bytes) } else { bytes }, mime));
    }
    // A copied video is cut by a run of the whole file too: the fMP4 header is the head of the run's first segment, so
    // a request for it joins the running run (`job::segment`) instead of starting one at segment 0.
    let made = transcode(transcoding, &dir, item, &plan, &speed_key, &cuts, n, output, timing, &links).await?;
    let bytes = match made {
        Made::Segment(bytes) | Made::Stored(bytes, _) => bytes,
        Made::Failed(error) => return Err(laravel::Error::msg(error)),
        Made::Stopped | Made::Relevel => return Err(laravel::abort(503)),
    };
    let (header, body) = if plan.fmp4 {
        let at = moof(&bytes).or_abort(500)?;
        (Some(bytes[..at].to_vec()), bytes[at..].to_vec())
    } else {
        (None, bytes)
    };
    // The head of a run's first segment is not that of segment 0 when the run started later: only the header is kept.
    let mut files = Vec::new();
    if n >= 0 {
        files.push((key(&dir, n), body.clone()));
    }
    if let Some(header) = &header {
        files.push((key(&dir, -1), header.clone()));
    }
    let answer = if n < 0 { header.unwrap_or_default() } else { body };
    store_behind(files, _making, n);
    timing.mark("write_background");
    Ok((answer, mime))
}

#[cfg(test)]
mod tests {
    use super::opening;

    #[test]
    fn a_stream_that_may_come_past_1080p_opens_the_decoder_for_it() {
        let steps = [(300_000, (1280, 720)), (5_000_000, (1920, 1080)), (14_000_000, (3840, 2160))];
        assert_eq!(opening(&steps, Some((1280, 720))), Some((3840, 2160)));
        assert_eq!(opening(&steps, Some((3840, 2160))), None, "its own header says it");
        assert_eq!(opening(&steps[..2], Some((1280, 720))), None, "1080p needs nothing");
    }
}
