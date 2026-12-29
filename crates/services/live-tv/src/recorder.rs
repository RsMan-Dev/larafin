//! The recorder: starts ffmpeg for the timers that are due, and finishes the recordings once their ffmpeg exits.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use laravel::container::singleton;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::process::{Process, RunningProcess};
use laravel::storage;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::metadata::Facts;
use crate::options::{Options, Show};
use larafin_db::{Channel, Item, Program, Recording, SeriesTimer, Timer, TunerHost, disk_file};
use larafin_settings::Transcoding;

/// The ffmpeg process of each timer that is recording, by timer id. A service, not a static: the recordings of an
/// application are its own, and the ticks and the stops reach them through the container.
pub(crate) struct RecorderState {
    running: Mutex<HashMap<Uuid, RunningProcess>>,
}

#[singleton]
async fn recorder_state() -> laravel::Result<RecorderState> {
    Ok(RecorderState { running: Mutex::new(HashMap::new()) })
}

/// Starts the timers that are due and finishes the recordings whose ffmpeg has exited; run every 10 seconds.
pub async fn tick() -> laravel::Result<()> {
    finish().await?;
    let now = laravel::now().timestamp();
    for timer in Timer::query().filter(Timer::status.eq("New")).get().await? {
        if timer.start_date.as_second() - i64::from(timer.pre_padding_seconds) <= now.as_second() {
            start(timer, now).await?;
        }
    }
    Ok(())
}

/// Stops the recording of `timer_id` if it runs; the file so far is kept, as a completed recording.
pub async fn stop(timer_id: Uuid) -> laravel::Result<()> {
    let state = laravel::resolve::<RecorderState>().await?;
    let process = state.running.lock().unwrap_or_else(PoisonError::into_inner).remove(&timer_id);
    if let Some(process) = process {
        let _ = process.stop(5.seconds()).await;
    }
    if let Some(mut recording) = Recording::first_where(Recording::timer_id.eq(timer_id) & Recording::status.eq("InProgress")).await? {
        update!(recording { status: "Completed".to_owned() }).await?;
        probe_again(&recording.path).await?;
    }
    if let Some(mut timer) = Timer::find(timer_id).await?
        && timer.status == "InProgress" {
            update!(timer { status: "Completed".to_owned() }).await?;
        }
    Ok(())
}

/// Deletes a recording's file from the media disk, then its row; a recording still running is stopped first.
pub(crate) async fn remove(recording: Recording) -> laravel::Result<()> {
    if let Some(timer_id) = recording.timer_id {
        stop(timer_id).await?;
    }
    let media = storage::disk("media")?;
    if media.exists(&recording.path).await? {
        media.delete(&recording.path).await?;
    }
    let items = Item::query().filter(Item::path.eq(recording.path.clone())).pluck(Item::id).await?;
    Item::destroy(items).await?;
    recording.delete().await?;
    Ok(())
}

/// Jellyfin's simultaneous stream limit: a tuner already sending `tuner_count` streams, to recordings or live viewers,
/// takes no more (0 is no limit). Each ffmpeg opens its own stream, so a channel recorded and watched holds two.
pub(crate) async fn tuner_full(channel: &Channel) -> laravel::Result<bool> {
    let Some(host) = TunerHost::find(channel.tuner_host_id).await? else { return Ok(false) };
    if host.tuner_count <= 0 {
        return Ok(false);
    }
    let channels = Channel::query().filter(Channel::tuner_host_id.eq(host.id)).select_column(Channel::id);
    let recording = Recording::query().filter(Recording::status.eq("InProgress") & Recording::channel_id.is_in(channels)).count().await?;
    let running = crate::hls::running().await?;
    let watched = Channel::query().filter(Channel::tuner_host_id.eq(host.id) & Channel::id.is_in(running)).count().await?;
    Ok(recording + watched >= host.tuner_count as u64)
}

/// Starts ffmpeg for `timer` at `now`, or marks the timer `Error` when it has no channel or its end has passed.
/// The file goes where the Live TV options say, and is an item of its recordings library from its first second.
pub(crate) async fn start(mut timer: Timer, now: Timestamp) -> laravel::Result<()> {
    let state = laravel::resolve::<RecorderState>().await?;
    let seconds = timer.end_date.as_second() + i64::from(timer.post_padding_seconds) - now.as_second();
    let channel = Channel::find(timer.channel_id).await?;
    let Some(channel) = channel.filter(|_| seconds > 0) else {
        update!(timer { status: "Error".to_owned() }).await?;
        return Ok(());
    };
    // Jellyfin retries a timer whose tuner is full until its end; ours stays `New` and is tried again next tick.
    if tuner_full(&channel).await? {
        return Ok(());
    }
    let program = match timer.program_id {
        Some(id) => Program::find(id).await?,
        None => None,
    };
    let p = program.as_ref();
    let show = Show {
        name: &timer.name,
        episode_title: p.and_then(|p| p.episode_title.as_deref()),
        season: p.and_then(|p| p.season_number),
        episode: p.and_then(|p| p.episode_number),
        year: p.and_then(|p| p.production_year),
        series: p.is_some_and(|p| p.is_series),
        movie: p.is_some_and(|p| p.is_movie),
        kids: p.is_some_and(|p| p.is_kids),
        sports: p.is_some_and(|p| p.is_sports),
        start: timer.start_date,
    };
    let options = Options::load().await?;
    // Jellyfin's EnsureFileUnique: a retry of the same programme writes a new file beside the first.
    let first = options.recording_path(&show);
    let mut path = first.clone();
    for n in 1.. {
        if !tokio::fs::try_exists(disk_file("media", &path)?).await? {
            break;
        }
        path = format!("{} - {n}.ts", first.trim_end_matches(".ts"));
    }
    let file = disk_file("media", &path)?;
    if let Some(dir) = file.parent() {
        tokio::fs::create_dir_all(dir).await?;
    }
    // An empty file first, so the item exists while ffmpeg writes over it.
    tokio::fs::write(&file, "").await?;
    let file = file.display().to_string();
    let ffmpeg = laravel::config().section::<Transcoding>().ffmpeg.clone();
    let seconds = seconds.to_string();
    let host = TunerHost::find(channel.tuner_host_id).await?.or_abort(404)?;
    let input = crate::input::args(&host, &channel.stream_url);
    let mut args = vec![ffmpeg.as_str(), "-nostdin", "-y", "-v", "error"];
    args.extend(input.iter().map(String::as_str));
    args.extend(["-i", channel.stream_url.as_str(), "-c", "copy", "-t", seconds.as_str(), file.as_str()]);
    let Ok(process) = Process::new(args).forever().start() else {
        update!(timer { status: "Error".to_owned() }).await?;
        return Ok(());
    };
    add_item(&options, &path, &Facts { show: &show, program: p }).await?;
    create!(Recording { timer_id: Some(timer.id), series_timer_id: timer.series_timer_id, channel_id: Some(channel.id), name: timer.name.clone(), episode_title: show.episode_title.map(str::to_owned), overview: p.and_then(|p| p.overview.clone()), path, start_date: timer.start_date, end_date: timer.end_date, status: "InProgress".to_owned() }).await?;
    update!(timer { status: "InProgress".to_owned() }).await?;
    state.running.lock().unwrap_or_else(PoisonError::into_inner).insert(timer.id, process);
    Ok(())
}

/// The item of a recording in the recordings library holding its folder: an episode named after the episode, or a movie.
/// The NFO files and guide image written beside it first, as Jellyfin's `RecordingsMetadataManager`, give its genres.
async fn add_item(options: &Options, path: &str, facts: &Facts<'_>) -> laravel::Result<()> {
    let rules = larafin_db::current_sort_rules().await?;
    let show = facts.show;
    let libraries = options.ensure_libraries().await?;
    let Some(library) = libraries.iter().find(|l| l.paths.iter().any(|p| path.starts_with(&format!("{p}/")))) else {
        return Ok(());
    };
    let parent = |p: &str| p.rsplit_once('/').map_or(String::new(), |(dir, _)| dir.to_owned());
    // The series folder holds the season folder, when there is one, which holds the file.
    let series_root = show.series.then(|| {
        let dir = parent(path);
        parent(&if show.season.is_some() { parent(&dir) } else { dir })
    });
    let ffprobe = laravel::config().section::<Transcoding>().ffprobe.clone();
    let nfos = if options.save_recording_nfo != Some(false) { crate::metadata::save_nfo(facts, path, series_root.as_deref()).await? } else { Vec::new() };
    let id = larafin_scan::add_recording(library, &ffprobe, path, series_root.as_deref(), &nfos).await?;
    let mut item = Item::find(id).await?.or_abort(500)?;
    let name = if show.series { show.episode_title.unwrap_or(show.name).to_owned() } else { item.name.clone() };
    let sort_name = rules.key_of(&item.kind, &name, item.parent_index_number, item.index_number);
    update!(item { name: name, sort_name: sort_name, overview: facts.program.and_then(|p| p.overview.clone()) }).await?;
    if options.save_recording_images != Some(false)
        && let Some(image) = crate::metadata::save_image(facts, path).await {
            larafin_metadata::add_image(&mut item, image).await?;
        }
    Ok(())
}

/// Takes the processes that have exited: `Completed` on success; otherwise the timer is tried again (see `conclude`).
async fn finish() -> laravel::Result<()> {
    let state = laravel::resolve::<RecorderState>().await?;
    let exited: Vec<Uuid> = state.running.lock().unwrap_or_else(PoisonError::into_inner).iter().filter(|(_, p)| !p.running()).map(|(id, _)| *id).collect();
    for id in exited {
        // A timer deleted since has no row left to finish: its process goes with `stop`.
        if Timer::find(id).await?.is_none() {
            continue;
        }
        let process = state.running.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
        let Some(process) = process else { continue };
        let ok = process.wait().await.is_ok_and(|r| r.successful());
        conclude(id, ok).await?;
    }
    // A restart loses the processes: their timers are closed with the file written so far.
    for timer in Timer::query().filter(Timer::status.eq("InProgress")).get().await? {
        if !state.running.lock().unwrap_or_else(PoisonError::into_inner).contains_key(&timer.id) {
            conclude(timer.id, true).await?;
        }
    }
    Ok(())
}

/// Jellyfin's end of `RecordStream`: an empty file is dropped; a failed recording before the programme's end is tried
/// again a minute later, up to 10 times, into a new file; otherwise the timer is done if a file is left, else deleted.
async fn conclude(timer_id: Uuid, ok: bool) -> laravel::Result<()> {
    let (Some(mut timer), Some(mut recording)) = (Timer::find(timer_id).await?, Recording::first_where(Recording::timer_id.eq(timer_id) & Recording::status.eq("InProgress")).await?) else {
        return Ok(());
    };
    let empty = !ok && disk_file("media", &recording.path)?.metadata().map_or(true, |m| m.len() == 0);
    let now = laravel::now().timestamp();
    if !ok && now < timer.end_date && timer.retry_count < 10 {
        let (start, retries) = (Timestamp::from_second(now.as_second() + 60)?, timer.retry_count + 1);
        update!(timer { status: "New".to_owned(), pre_padding_seconds: 0, start_date: start, retry_count: retries }).await?;
    } else if empty {
        timer.delete().await?;
    } else {
        update!(timer { status: "Completed".to_owned() }).await?;
    }
    if empty {
        return remove(recording).await;
    }
    update!(recording { status: "Completed".to_owned() }).await?;
    probe_again(&recording.path).await?;
    if let Some(series) = recording.series_timer_id
        && let Some(series) = SeriesTimer::find(series).await? {
            keep_latest(&series).await?;
        }
    Ok(())
}

/// The item of a finished recording is probed again: it was added while its file was still empty.
async fn probe_again(path: &str) -> laravel::Result<()> {
    if let Some(item) = Item::first_where(Item::path.eq(path.to_owned())).await? {
        let ffprobe = laravel::config().section::<Transcoding>().ffprobe.clone();
        // A file stopped before any packet cannot be probed: the recording still ends.
        if let Err(error) = larafin_scan::refresh_stack(&ffprobe, item.id, &[path]).await {
            tracing::warn!("probing the recording {path}: {error}");
        }
    }
    Ok(())
}

/// Removes the recordings of `series` beyond its `keep_up_to` newest ones.
async fn keep_latest(series: &SeriesTimer) -> laravel::Result<()> {
    if series.keep_up_to <= 0 {
        return Ok(());
    }
    let old = Recording::query().filter(Recording::series_timer_id.eq(series.id) & Recording::status.eq("Completed")).order_by(Recording::start_date.desc()).offset(series.keep_up_to as u64).get().await?;
    for recording in old {
        remove(recording).await?;
    }
    Ok(())
}
