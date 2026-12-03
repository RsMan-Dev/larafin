//! The recorder: starts ffmpeg for the timers that are due, and finishes the recordings once their ffmpeg exits.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

use laravel::model::{create, update};
use laravel::process::{Process, RunningProcess};
use laravel::prelude::*;
use laravel::storage;
use laravel::str::Uuid;
use laravel::time::{Dates, Timestamp};

use crate::config::transcoding::Transcoding;
use crate::models::{Channel, Program, Recording, SeriesTimer, Timer, disk_file};

/// The ffmpeg process of each timer that is recording, by timer id.
static RUNNING: LazyLock<Mutex<HashMap<Uuid, RunningProcess>>> = LazyLock::new(Default::default);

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
    let process = RUNNING.lock().unwrap().remove(&timer_id);
    if let Some(process) = process {
        let _ = process.stop(5.seconds()).await;
    }
    if let Some(mut recording) = Recording::first_where(Recording::timer_id.eq(timer_id) & Recording::status.eq("InProgress")).await? {
        update!(recording { status: "Completed".to_owned() }).await?;
    }
    if let Some(mut timer) = Timer::find(timer_id).await? {
        if timer.status == "InProgress" {
            update!(timer { status: "Completed".to_owned() }).await?;
        }
    }
    Ok(())
}

/// Deletes a recording's file from the media disk, then its row; a recording still running is stopped first.
pub async fn remove(recording: Recording) -> laravel::Result<()> {
    if let Some(timer_id) = recording.timer_id {
        stop(timer_id).await?;
    }
    let media = storage::disk("media")?;
    if media.exists(&recording.path).await? {
        media.delete(&recording.path).await?;
    }
    recording.delete().await?;
    Ok(())
}

/// Starts ffmpeg for `timer` at `now`, or marks the timer `Error` when it has no channel or its end has passed.
async fn start(mut timer: Timer, now: Timestamp) -> laravel::Result<()> {
    let seconds = timer.end_date.as_second() + i64::from(timer.post_padding_seconds) - now.as_second();
    let channel = Channel::find(timer.channel_id).await?;
    let Some(channel) = channel.filter(|_| seconds > 0) else {
        update!(timer { status: "Error".to_owned() }).await?;
        return Ok(());
    };
    let path = format!("recordings/{} {}.ts", file_name(&timer.name), now.format("%Y-%m-%d %H-%M-%S"));
    std::fs::create_dir_all(disk_file("media", "recordings")?)?;
    let file = disk_file("media", &path)?.display().to_string();
    let ffmpeg = laravel::config().section::<Transcoding>().ffmpeg.clone();
    let seconds = seconds.to_string();
    let args = [ffmpeg.as_str(), "-nostdin", "-v", "error", "-i", channel.stream_url.as_str(), "-c", "copy", "-t", seconds.as_str(), file.as_str()];
    let Ok(process) = Process::new(args).forever().start() else {
        update!(timer { status: "Error".to_owned() }).await?;
        return Ok(());
    };
    let program = match timer.program_id {
        Some(id) => Program::find(id).await?,
        None => None,
    };
    create!(Recording { timer_id: Some(timer.id), series_timer_id: timer.series_timer_id, channel_id: Some(channel.id), name: timer.name.clone(), episode_title: program.as_ref().and_then(|p| p.episode_title.clone()), overview: program.as_ref().and_then(|p| p.overview.clone()), path, start_date: timer.start_date, end_date: timer.end_date, status: "InProgress".to_owned() }).await?;
    update!(timer { status: "InProgress".to_owned() }).await?;
    RUNNING.lock().unwrap().insert(timer.id, process);
    Ok(())
}

/// Takes the processes that have exited: `Completed` on success; otherwise the timer is `Error` and its partial file is removed.
async fn finish() -> laravel::Result<()> {
    let exited: Vec<Uuid> = RUNNING.lock().unwrap().iter().filter(|(_, p)| !p.running()).map(|(id, _)| *id).collect();
    for id in exited {
        let process = RUNNING.lock().unwrap().remove(&id);
        let Some(process) = process else { continue };
        let ok = process.wait().await.is_ok_and(|r| r.successful());
        conclude(id, ok).await?;
    }
    // A restart loses the processes: their timers are closed with the file written so far.
    for timer in Timer::query().filter(Timer::status.eq("InProgress")).get().await? {
        if !RUNNING.lock().unwrap().contains_key(&timer.id) {
            conclude(timer.id, true).await?;
        }
    }
    Ok(())
}

async fn conclude(timer_id: Uuid, ok: bool) -> laravel::Result<()> {
    let (Some(mut timer), Some(recording)) = (Timer::find(timer_id).await?, Recording::first_where(Recording::timer_id.eq(timer_id)).await?) else {
        return Ok(());
    };
    if !ok {
        update!(timer { status: "Error".to_owned() }).await?;
        return remove(recording).await;
    }
    update!(timer { status: "Completed".to_owned() }).await?;
    let mut recording = recording;
    update!(recording { status: "Completed".to_owned() }).await?;
    if let Some(series) = recording.series_timer_id {
        if let Some(series) = SeriesTimer::find(series).await? {
            keep_latest(&series).await?;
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

/// The name as a file name: letters, digits, spaces and dashes kept, anything else becomes `_`.
fn file_name(name: &str) -> String {
    name.chars().map(|c| if c.is_alphanumeric() || " -".contains(c) { c } else { '_' }).collect()
}
