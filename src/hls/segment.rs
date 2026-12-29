//! Segments of the HLS streams: from the cache, else taken from the run of the stream that gets there, each made once
//! however many requests ask for it.

use std::collections::HashSet;
use std::path::Path;
use std::process::Stdio;
use std::sync::{LazyLock, Mutex};

use laravel::cache;
use laravel::http::{Response, Streamed};
use laravel::prelude::*;
use laravel::storage::{self, Disk};
use laravel::stream::TryStreamExt;
use sha2::{Digest, Sha256};
use tokio::io::AsyncReadExt;

use super::job::{self, Made};
use super::timing::Timing;
use super::turn::{Turn, turn};
use super::{
    CACHED_SEGMENT_LIMIT, Cut, HARDWARE_FAILED, MAKING, Output, Plan, args, ceiling, cuts, hardware, live, network, plan, planned,
    runtime_of, speed, stamp, uncapped, width_at,
};
use crate::config::transcoding::Transcoding;
use crate::jellyfin::client;
use crate::models::Item;

/// Segment `n` of `item` for `output` (-1: the fMP4 header) and its content type, from the cache, else made (`made`); the
/// size served is kept for the device's adaptive bitrate.
pub async fn segment(
    transcoding: &Transcoding,
    item: &Item,
    n: i64,
    output: &Output,
    timing: &mut Timing,
) -> laravel::Result<(Vec<u8>, &'static str)> {
    // A stream ended at its cap (`network::end`): the player's error makes it start again from PlaybackInfo. 410 is not
    // retried as a passing failure would be.
    if output.play_session_id.as_deref().is_some_and(network::ended) {
        return Err(laravel::abort(410));
    }
    let options = hardware::options().await?;
    timing.mark("options");
    // The device's ABR decides its rung on each segment asked, before the plan takes the limit it sets.
    let device = output.device_id.as_deref().filter(|_| n >= 0);
    if let Some(device) = device {
        network::prepare(device).await;
    }
    let base = planned(item, output, &options);
    if let (Some(device), Some(top)) = (device, ceiling(item, output, &base)) {
        let width = |rate: i64| width_at(output, rate - base.audio_param);
        // A switch restarts the stream unless the plan's segments take the cap in place (`in_place`).
        let owner = job::Owner { device: Some(device.to_owned()), session: output.play_session_id.clone() };
        network::asked(device, n, top, !super::in_place(item, &base), live::settling(&owner, n), &width);
    } else if let Some(device) = device {
        // A stream that cannot be lightened where it plays is measured all the same: it starts again before it stalls.
        network::measure(device, n);
    }
    let mut plan = plan(item, output, &options);
    // The client's stored profile is read as a stream starts (once per stream: `client::load` keeps the memory copy).
    if let (Some(device), true) = (output.device_id.as_deref(), n <= 0) {
        client::load(device).await?;
    }
    let memory = cache::store("memory")?;
    let source = item
        .media_data()
        .and_then(|m| m.streams.iter().find(|s| s.kind == "Video"));
    // A copy that may turn into an encoding is told how: the two are one stream (`live`).
    if !plan.copy_video || (super::in_place(item, &plan) && !transcoding.live_encoder.is_empty()) {
        let caps = hardware::caps(&transcoding.ffmpeg).await?;
        timing.mark("caps");
        let failed = memory.has(HARDWARE_FAILED).await?;
        timing.mark("hw_failed");
        plan.video = hardware::Video::choose(&options, &caps, source, plan.hevc, plan.burn.is_some(), failed);
        // An encoder that cannot place its key frames cannot take over a copy's playlist: the copy goes on.
        if plan.keyed && !plan.copy_video && plan.video.gop_only() && transcoding.live_encoder.is_empty() {
            plan = uncapped(item, output, &options);
        }
    }
    let file = item.local_path()?;
    // The plan as chosen names the stream's speed level; `fit` may then lighten the plan that gets the segments.
    let speed_key = format!("{plan:?}");
    speed::fit(item.id, &speed_key, &mut plan).await?;
    timing.mark("speed");
    let served = match plan.copy_video {
        true => item.media_data().and_then(|m| crate::jellyfin::resources::container_bitrate(item, m)),
        false => plan.video_bitrate.map(|v| v + plan.audio_param),
    };
    if let (Some(device), Some(rate), true) = (output.device_id.as_deref(), served, n >= 0) {
        network::serving(device, rate, super::in_place(item, &plan));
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
    let _making = turn(&MAKING, key(&dir, n)).await;
    timing.mark("turn");
    if options.enable_segment_deletion && n >= 0 {
        let length = plan.segment_ms as f64 / 1000.0;
        prune(&cache, &dir, n, length, options.segment_keep_seconds).await?;
        timing.mark("prune");
    }
    // The cuts are known before the cache is read: the segment's end is the device's reserve, a cached one asked too.
    let cuts = cuts(&transcoding.ffprobe, item, &plan).await?;
    if let (Some(device), Some(cut)) = (device, usize::try_from(n).ok().and_then(|i| cuts.get(i))) {
        network::requested(device, n, cut.start, cut.end);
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
        let mut made = transcode(transcoding, &dir, item, &plan, &speed_key, &cuts, n, output, timing).await?;
        // A run stopped below real time: the level it was lightened to is in the cache, and the request asks again with it.
        while matches!(made, Made::Relevel) {
            speed::fit(item.id, &speed_key, &mut plan).await?;
            timing.mark("relevel_speed");
            dir = shape(item, &plan, &file).await;
            timing.mark("relevel_shape");
            made = transcode(transcoding, &dir, item, &plan, &speed_key, &cuts, n, output, timing).await?;
        }
        if let (Made::Failed(error), true) = (&made, plan.video.hardware()) {
            // Not in Jellyfin: after a hardware failure, encode in software for an hour.
            // shortcut: an fMP4 header sent from the hardware encoder is not resent; a player that rejects the mix reloads.
            tracing::warn!(encoder = %plan.video.encoder, error = %error, "hardware encoding failed");
            memory.put(HARDWARE_FAILED, true, 1.hours()).await?;
            timing.mark("hw_failed_put");
            let caps = hardware::caps(&transcoding.ffmpeg).await?;
            timing.mark("caps_fallback");
            plan.video = hardware::Video::choose(
                &hardware::options().await?,
                &caps,
                source,
                plan.hevc,
                plan.burn.is_some(),
                true,
            );
            timing.mark("options_fallback");
            dir = shape(item, &plan, &file).await;
            timing.mark("shape_fallback");
            made = transcode(transcoding, &dir, item, &plan, &speed_key, &cuts, n, output, timing).await?;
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
    let made = transcode(transcoding, &dir, item, &plan, &speed_key, &cuts, n, output, timing).await?;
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

/// Writes `files` to the cache and purges it, behind the answer: a background task in the request's application context
/// keeps the segment's `making` turn until the write is done, so a second request for it waits, then finds the cache.
fn store_behind(files: Vec<(String, Vec<u8>)>, making: Turn, n: i64) {
    let task = laravel::task::background(async move {
        let _making = making;
        let stored: laravel::Result<()> = async {
            let cache = storage::disk("local")?;
            for (path, bytes) in files {
                cache.put(&path, bytes).await?;
            }
            purge(&cache).await
        }
        .await;
        if let Err(error) = stored {
            tracing::warn!(%error, segment = n, "segment not cached");
        }
        Ok(())
    });
    if let Err(error) = task {
        tracing::warn!(%error, segment = n, "segment cache write not started");
    }
}

/// The response of segment `n` of `output` with its `bytes`, streamed in chunks. One info line is logged when the body
/// ends: `completed` when the client took all of it, else it was dropped (an aborted body). `requested`: the request's start.
// The counts are read by `Delivery`'s drop, which the generator's lints cannot see.
#[allow(unused_assignments)]
pub fn response(bytes: Vec<u8>, mime: &'static str, n: i64, output: &Output, requested: std::time::Instant) -> Response {
    const CHUNK: usize = 64 * 1024;
    let mut log = Delivery {
        segment: n,
        play_session: output.play_session_id.clone(),
        device: output.device_id.clone(),
        bytes: bytes.len(),
        sent: 0,
        requested,
        first_byte: None,
        completed: false,
    };
    // The delivery (its first chunk polled to the end of the body) is reported to the device's ABR; the fMP4 header (n -1)
    // and a body dropped before its end are not: a client that left is no measurement of the link.
    let device = output.device_id.clone().filter(|_| n >= 0);
    let chunks = laravel::stream::stream! {
        // Reported as the body starts: the server may not poll a body past its last chunk, and the ABR's sample is taken
        // at the device's next request (`network::asked`), from this instant.
        if let Some(device) = &device {
            network::delivered(device, n, std::time::Instant::now(), bytes.len());
        }
        let mut cut = false;
        for chunk in bytes.chunks(CHUNK) {
            // Its stream is to start again: what is left of a heavy segment would keep the link from the lighter one.
            cut = log.play_session.as_deref().is_some_and(network::ended);
            if cut {
                yield Err(std::io::Error::new(std::io::ErrorKind::ConnectionAborted, "play session ended"));
                break;
            }
            log.first_byte.get_or_insert_with(|| requested.elapsed());
            yield Ok(chunk.to_vec());
            log.sent += chunk.len();
            if let Some(device) = &device {
                network::sending(device, n, log.sent, bytes.len());
            }
        }
        log.completed = !cut;
    };
    let mut response = Response::new(laravel::axum::body::Body::from_stream(chunks));
    response.headers_mut().insert(http::header::CONTENT_TYPE, http::HeaderValue::from_static(mime));
    response
}

/// What a segment's body delivered, logged when the body ends (`response`).
struct Delivery {
    segment: i64,
    play_session: Option<String>,
    device: Option<String>,
    bytes: usize,
    sent: usize,
    requested: std::time::Instant,
    first_byte: Option<std::time::Duration>,
    completed: bool,
}

impl Drop for Delivery {
    fn drop(&mut self) {
        tracing::info!(
            segment = self.segment,
            play_session = ?self.play_session,
            device = ?self.device,
            bytes = self.bytes,
            sent = self.sent,
            first_byte_ms = ?self.first_byte.map(|d| d.as_millis() as u64),
            body_ms = self.requested.elapsed().as_millis() as u64,
            completed = self.completed,
            "segment delivered"
        );
    }
}

/// The seconds a run may stay ahead of the segment asked before it pauses, by default: the floor of the player's reserve's
/// tenth, `AHEAD_FLOOR`, or `AHEAD_SEGMENTS` segments when those are longer.
const AHEAD_FLOOR: f64 = 12.0;
const AHEAD_SEGMENTS: f64 = 4.0;

fn ahead_delay(length: f64) -> f64 {
    (AHEAD_SEGMENTS * length).max(AHEAD_FLOOR)
}

/// The speed a run is read at once it has its lead (`burst`), as a share of real time: enough to keep ahead of the player
/// without taking every core.
const READ_RATE: f64 = 1.5;
/// The seconds of film a run makes at full speed for a player not seen full yet (`network::fills_to`): one that holds more is
/// filled a little slower, at `READ_RATE`.
const FIRST_FILL: f64 = 50.0;

/// The seconds of film a new run reads at full speed: its lead over the player, plus what the player's reserve lacks (all of
/// it at a start or after a seek).
fn burst(length: f64, reserve: Option<f64>, fills_to: Option<f64>) -> f64 {
    ahead_delay(length) + (fills_to.unwrap_or(FIRST_FILL) - reserve.unwrap_or(0.0)).max(0.0)
}

/// `args` reading the file at `READ_RATE` after `burst` seconds: input options, so before the first input's own.
fn paced(mut args: Vec<std::ffi::OsString>, burst: f64) -> Vec<std::ffi::OsString> {
    if let Some(at) = args.iter().position(|a| a == "-ss").or_else(|| args.iter().position(|a| a == "-i")) {
        let options = ["-readrate".to_owned(), READ_RATE.to_string(), "-readrate_initial_burst".to_owned(), format!("{burst:.1}")];
        args.splice(at..at, options.map(Into::into));
    }
    args
}

/// The subtitles being read, by item and track: one reader each.
static READING: LazyLock<Mutex<HashSet<(laravel::str::Uuid, u32)>>> = LazyLock::new(Default::default);
/// The tracks that could not be read, until the server restarts: the film plays without them.
static UNREAD: LazyLock<Mutex<HashSet<(laravel::str::Uuid, u32)>>> = LazyLock::new(Default::default);

/// A track being read: no longer once this is dropped, however the reading ends.
struct Reading((laravel::str::Uuid, u32));

impl Drop for Reading {
    fn drop(&mut self) {
        READING.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&self.0);
    }
}

/// The subtitle a plan draws.
pub(super) enum Drawn {
    /// As the plan names it: a picture track, or an external file.
    AsPlanned,
    /// Read from the film into the cache, under this key.
    Read(String),
    /// Being read, or unreadable: the film never waits for it, and it joins the picture once read.
    Late,
}

/// The embedded SubRip or ASS track `plan` draws, read apart: from the film, ffmpeg's filter reads the whole file before the
/// first picture. Its reading starts here when it was not made yet: the playlist calls this too, a second before a segment.
pub(super) async fn drawn_track(ffmpeg: &str, file: &Path, item: laravel::str::Uuid, plan: &Plan) -> Drawn {
    let Some((track, _)) = plan.burn.as_ref().filter(|(track, _)| !track.is_external) else { return Drawn::AsPlanned };
    let ass = match track.codec.as_deref() {
        Some("subrip" | "srt") => false,
        Some("ass" | "ssa") => true,
        _ => return Drawn::AsPlanned,
    };
    let Some(index) = track.index.and_then(|i| u32::try_from(i).ok()) else { return Drawn::AsPlanned };
    if let Some(key) = super::subtitles::read_already(file, item, index, ass).await {
        return Drawn::Read(key);
    }
    let reading = (item, index);
    if UNREAD.lock().unwrap().contains(&reading) || !READING.lock().unwrap().insert(reading) {
        return Drawn::Late;
    }
    let guard = Reading(reading);
    let (ffmpeg, file) = (ffmpeg.to_owned(), file.to_owned());
    laravel::task::spawn(async move {
        let _reading = guard;
        let read = if ass { super::subtitles::drawn(&ffmpeg, &file, item, index).await } else { super::subtitles::track(&ffmpeg, &file, item, index, &[], "srt").await };
        if let Err(error) = read {
            tracing::warn!(%error, "drawn subtitles not read: the film plays without them");
            UNREAD.lock().unwrap().insert(reading);
        }
    });
    Drawn::Late
}

/// Segment `n` of a transcoded `plan`: from the run of its stream that gets there, else from a new run (`job::segment`).
/// `speed_key` is the plan as chosen, before its speed level: the run is lightened under that key when below real time.
#[allow(clippy::too_many_arguments)]
async fn transcode(
    transcoding: &Transcoding,
    dir: &str,
    item: &Item,
    plan: &Plan,
    speed_key: &str,
    cuts: &[Cut],
    n: i64,
    output: &Output,
    timing: &mut Timing,
) -> laravel::Result<job::Made> {
    let file = item.local_path()?;
    let options = hardware::options().await?;
    timing.mark("options_transcode");
    let drawn = drawn_track(&transcoding.ffmpeg, &file, item.id, plan).await;
    let late = matches!(drawn, Drawn::Late);
    let mut changed = plan.clone();
    match (drawn, changed.burn.as_mut()) {
        (Drawn::Read(key), Some((track, _))) => (track.is_external, track.uploaded, track.path) = (true, true, Some(key)),
        (Drawn::Late, _) => changed.burn = None,
        _ => {}
    }
    let plan = &changed;
    // Without its subtitle, a segment is kept apart: the next playback has it drawn.
    let bare = format!("{dir}-bare");
    let dir = if late { bare.as_str() } else { dir };
    timing.mark("burnt_track");
    let climb = (!plan.copy_video && !plan.video.hardware()).then(|| speed::Climb {
        item: item.id,
        plan_key: speed_key.to_owned(),
        fmp4: plan.fmp4,
    });
    // TranscodingThrottler: when the admin enabled it, a run of five minutes or more pauses while it is ahead of the player by
    // their delay. Otherwise a run for a device that encodes its video stays a few segments ahead (`ahead_delay`), so it
    // does not encode the whole film while the player has what it needs.
    let throttle = if options.enable_throttling {
        let runtime = runtime_of(item.media_data().and_then(|m| m.duration_ticks), item.runtime_seconds).unwrap_or_default();
        (runtime >= 300.0).then(|| options.throttle_delay_seconds.max(60) as f64)
    } else {
        (output.device_id.is_some() && !plan.copy_video).then(|| ahead_delay(plan.segment_ms as f64 / 1000.0))
    };
    let pace = output
        .device_id
        .as_deref()
        .filter(|_| !plan.copy_video)
        .map(|device| burst(plan.segment_ms as f64 / 1000.0, network::reserve(device), network::fills_to(device)));
    let pace = |args: Vec<std::ffi::OsString>| match pace {
        Some(burst) => paced(args, burst),
        None => args,
    };
    let owner = job::Owner {
        device: output.device_id.clone(),
        session: output.play_session_id.clone(),
    };
    let ext = if plan.fmp4 { "mp4" } else { "ts" };
    let length = plan.segment_ms as f64 / 1000.0;
    // TranscodingTempPath empty: the transcode dir; else an `hls` folder under it, so the clearing never reaches the path itself.
    let root = match options.transcoding_temp_path.as_deref().filter(|p| !p.is_empty()) {
        Some(temp) => Path::new(temp).join("hls"),
        None => Path::new(&transcoding.transcode_dir).to_path_buf(),
    };
    let drawable = plan.burn.as_ref().is_none_or(|(track, rank)| !super::text(track) || args::drawn(&file, track, *rank).is_ok());
    let media = item.media_data();
    let source = media.and_then(|m| m.streams.iter().find(|s| s.kind == "Video"));
    let whole = media.and_then(|m| crate::jellyfin::resources::container_bitrate(item, m));
    let known = output.device_id.is_some() || output.play_session_id.is_some();
    let setting = live::Setting::of(plan, source, whole).filter(|_| drawable && known && !transcoding.live_encoder.is_empty() && live::takes(item.id));
    // The fMP4 header (-1) is the head of the first segment.
    let made = n.max(0);
    if let (Some((setting, stable)), Some(cut)) = (setting, cuts.get(made as usize)) {
        let reserve = output.device_id.as_deref().and_then(network::reserve);
        let spec = live::Spec {
            program: transcoding.live_encoder.clone(),
            // The libraries of the ffmpeg in use, beside it.
            libraries: Path::new(&transcoding.ffmpeg).with_file_name("lib"),
            item: item.id,
            file: file.clone(),
            setting,
            stable,
            dir: dir.to_owned(),
            start: cut.start,
            steps: super::translate::ladder(item, output, &options).into_iter().map(|(_, size)| size).collect(),
            cuts: plan.keyed.then(|| cuts.iter().skip(made as usize).map(|cut| cut.start).collect()),
            length,
            burst: burst(length, reserve, output.device_id.as_deref().and_then(network::fills_to)),
            read_rate: READ_RATE,
            payable: output.device_id.as_deref().and_then(network::payable),
            plan: plan.clone(),
        };
        if let Some((bytes, dir)) = live::segment(&root, owner.clone(), spec, made).await? {
            timing.mark("live");
            return Ok(Made::Stored(bytes, dir));
        }
        if plan.video.hardware() && !plan.copy_video {
            return Ok(job::Made::Failed("the encoder failed on the graphics card".to_owned()));
        }
    }
    // The encoder's run, if one was going, is taken over: one encoding per playback.
    live::stop(&owner);
    let made = job::segment(
        &root,
        dir,
        ext,
        plan.keyed,
        owner,
        n,
        length,
        throttle,
        climb,
        timing,
        |files, from| match (plan.copy_video, plan.keyed) {
            (true, _) => args::copy_run(&transcoding.ffmpeg, &file, plan, cuts, from, files),
            (false, true) => args::cut_run(&transcoding.ffmpeg, &file, plan, cuts, from, files).map(pace),
            (false, false) => args::continuous(&transcoding.ffmpeg, &file, plan, cuts, from, files).map(pace),
        },
    )
    .await?;
    Ok(match made {
        Made::Segment(bytes) if late => Made::Stored(bytes, bare),
        made => made,
    })
}

/// What ffmpeg writes for a plan: bumped when its arguments change the segments, so that a cache made before is not served.
/// 2: no chapter track. 3: picture subtitles stretched to the video. 4: a copied video cut by one run. 5: copy cuts and fMP4 headers fixed. 6: copy cuts counted from the first packet's real pts.  7: fMP4 copy runs one second later, no negative tfdt. 8: keyed transcodes. 9: a segment's audio starts at the key frame's dts, encoded audio on its frame grid. 10: a run from 0:00 is not shifted. 11: the cuts of a film whose picture starts late. 12: a copy run's sound starts where an encoded one's ends, and keyed frames keep their own times. 13: the index behind a second seek head is read, and so are its key frames. 14: frames keep their own times. 15: copies made by the encoder; every fMP4 one second later.
const SEGMENT_FORMAT: u32 = 15;

/// The cache directory of the segments of `item` made with `plan`: hashed from the plan, the segment format and the file's size and date.
async fn shape(item: &Item, plan: &Plan, file: &Path) -> String {
    let digest = Sha256::digest(format!("{SEGMENT_FORMAT}{plan:?}{}", stamp(file).await));
    format!("hls-cache/{}/{}", item.id.simple(), hex::encode(&digest[..8]))
}

/// The fMP4 header of a segment that comes behind its own, and the rest.
fn split(mp4: bool, mut bytes: Vec<u8>) -> (Option<Vec<u8>>, Vec<u8>) {
    match moof(&bytes).filter(|at| mp4 && *at > 0) {
        Some(at) => {
            let body = bytes.split_off(at);
            (Some(bytes), body)
        }
        None => (None, bytes),
    }
}

/// Where the first `moof` box starts: what comes before is the fMP4 header.
fn moof(bytes: &[u8]) -> Option<usize> {
    let mut at = 0;
    while let Some(head) = bytes.get(at..at + 8) {
        if &head[4..] == b"moof" {
            return Some(at);
        }
        let size = u32::from_be_bytes(head[..4].try_into().ok()?) as usize;
        at += Some(size).filter(|&s| s >= 8)?;
    }
    None
}

/// Drops the oldest cached files while `hls-cache/` is over `hls_cache_max_bytes`; runs at most once a minute.
pub(super) async fn purge(cache: &Disk) -> laravel::Result<()> {
    if !cache::add("hls:purge", true, 1.minutes()).await? {
        return Ok(());
    }
    let started = std::time::Instant::now();
    let max = laravel::config().section::<Transcoding>().hls_cache_max_bytes;
    let paths: Vec<String> = cache.all_files("hls-cache").try_collect().await?;
    let listed = paths.len();
    let mut entries = Vec::new();
    let mut total = 0;
    for path in paths {
        let size = cache.size(&path).await?;
        total += size;
        entries.push((cache.last_modified(&path).await?, size, path));
    }
    entries.sort();
    let mut deleted = 0;
    for (_, size, path) in entries {
        if total <= max {
            break;
        }
        cache.delete(&path).await?;
        total -= size;
        deleted += 1;
    }
    let elapsed = started.elapsed().as_millis();
    if elapsed > 200 {
        tracing::warn!(listed, deleted, elapsed_ms = elapsed as u64, "hls cache purge slow");
    }
    Ok(())
}

/// Deletes the segments of `dir` the player will not seek back to (EnableSegmentDeletion).
async fn prune(
    cache: &Disk,
    dir: &str,
    requested: i64,
    segment_seconds: f64,
    keep_seconds: i64,
) -> laravel::Result<()> {
    let paths: Vec<String> = cache.all_files(dir).try_collect().await?;
    let index = |path: &String| Path::new(path).file_stem()?.to_str()?.parse::<i64>().ok();
    let existing: Vec<i64> = paths.iter().filter_map(index).collect();
    for n in stale_segments(requested, segment_seconds, keep_seconds, &existing) {
        for path in paths.iter().filter(|path| index(path) == Some(n)) {
            drop(cache.delete(path).await);
        }
    }
    Ok(())
}

/// The indexes of `existing` more than `keep_seconds` before segment `requested`; the fMP4 header (-1) is never one.
fn stale_segments(requested: i64, segment_seconds: f64, keep_seconds: i64, existing: &[i64]) -> Vec<i64> {
    let keep = if keep_seconds <= 0 { 720 } else { keep_seconds };
    let floor = requested as f64 - keep as f64 / segment_seconds;
    existing
        .iter()
        .copied()
        .filter(|&n| n >= 0 && (n as f64) < floor)
        .collect()
}

/// The progressive transcode of `item` for `output`, written to the client as ffmpeg makes it: Jellyfin's answer to
/// `/Videos/{id}/stream` without `Static`. `container` is `mp4`, `ts`, else Matroska.
pub async fn progressive(transcoding: &Transcoding, item: &Item, output: &Output, container: &str) -> laravel::Result<Streamed> {
    let options = hardware::options().await?;
    let mut plan = plan(item, output, &options);
    if !plan.copy_video {
        let caps = hardware::caps(&transcoding.ffmpeg).await?;
        let failed = cache::store("memory")?.has(HARDWARE_FAILED).await?;
        let source = item.media_data().and_then(|m| m.streams.iter().find(|s| s.kind == "Video"));
        plan.video = hardware::Video::choose(&options, &caps, source, plan.hevc, plan.burn.is_some(), failed);
    }
    let file = item.local_path()?;
    let start = output.start_time_ticks.unwrap_or_default() as f64 / 10_000_000.0;
    let args = args::progressive(&transcoding.ffmpeg, &file, &plan, start, container)?;
    let mut child = tokio::process::Command::new(&args[0])
        .args(&args[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut stdout = child.stdout.take().or_abort(500)?;
    // The child lives as long as the response: a client that leaves drops the stream, which kills ffmpeg.
    let chunks = laravel::stream::stream! {
        let _child = child;
        let mut buf = vec![0u8; 64 * 1024];
        while let Ok(n @ 1..) = stdout.read(&mut buf).await {
            yield buf[..n].to_vec();
        }
    };
    Ok(Streamed::new(chunks))
}

#[cfg(test)]
mod tests {
    #[test]
    fn stale_segments_keep_720_seconds_behind_the_asked_one() {
        let existing: Vec<i64> = (-1..200).collect();
        let stale = super::stale_segments(200, 6.0, 720, &existing);
        assert_eq!(stale, (0..80).collect::<Vec<i64>>());
        assert_eq!(super::stale_segments(200, 6.0, 0, &existing), stale);
        assert!(super::stale_segments(10, 6.0, 720, &existing).is_empty());
    }

    #[test]
    fn moof_splits_the_fmp4_header() {
        let bytes = [
            &[0, 0, 0, 8][..],
            b"ftyp",
            &[0, 0, 0, 8],
            b"moov",
            &[0, 0, 0, 8],
            b"moof",
        ]
        .concat();
        assert_eq!(super::moof(&bytes), Some(16));
    }
}
