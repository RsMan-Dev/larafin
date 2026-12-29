//! The work of Jellyfin's scheduled tasks that larafin runs through `RunTask`, with progress, cancellation and last result.

use std::path::Path;
use std::time::Duration;

use laravel::cache;
use laravel::db::{self, col};
use laravel::prelude::*;
use laravel::queue::{Queueable, job};
use larafin_playback::WATCHED;
use larafin_settings::{Tmdb, Transcoding};
use larafin_task_progress::progress_key;
use serde::{Deserialize, Serialize};

use crate::task_cleanup::{clean_activity_log, delete_cache_files, delete_transcode_files, optimize_database, sweep};
use crate::task_downloads::{download_lyrics, download_subtitles};
use crate::task_media::{audio_normalization, extract_media_segments, keyframe_extraction, refresh_chapter_images, refresh_people};

pub(crate) const DAY: u64 = 86_400;

/// The end of a run, as Jellyfin's `TaskResult`.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Outcome {
    pub start_time_utc: String,
    pub end_time_utc: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

pub fn cancel_key(id: &str) -> String {
    format!("task:{id}:cancel")
}

pub fn outcome_key(id: &str) -> String {
    format!("task:{id}:outcome")
}

/// The longest a task waits for the playbacks to end before each of its items: a report left behind must not block it for good.
const LONGEST_WAIT: Duration = Duration::from_secs(6 * 3600);

/// Whether someone watches something now, on any device.
pub async fn watched() -> laravel::Result<bool> {
    cache::has(WATCHED).await
}

/// Shares the percentage with the API whenever its whole part moves; a cancelled task stops at its next report.
pub(crate) struct Progress {
    id: String,
    shown: i64,
}

impl Progress {
    /// Called between two items: the task waits here while someone watches, unless it is cancelled.
    pub async fn report(&mut self, percent: f64) -> laravel::Result<()> {
        let since = std::time::Instant::now();
        while watched().await? && since.elapsed() < LONGEST_WAIT {
            if cache::get::<bool>(&cancel_key(&self.id)).await?.is_some() {
                return Err(laravel::Error::msg("cancelled"));
            }
            tokio::time::sleep(Duration::from_secs(20)).await;
        }
        if percent as i64 == self.shown {
            return Ok(());
        }
        self.shown = percent as i64;
        if cache::get::<bool>(&cancel_key(&self.id)).await?.is_some() {
            return Err(laravel::Error::msg("cancelled"));
        }
        cache::put(&progress_key(&self.id), percent, 1.days()).await
    }
}

/// Runs one of Jellyfin's scheduled tasks larafin does in a single pass; the task keeps its own outcome.
#[derive(Queueable)]
pub struct RunTask {
    pub id: String,
}

/// A Jellyfin task walks the whole library: the worker's minute would cut it off.
#[job(name = "app::jobs::run_task::RunTask", timeout = 12.hours())]
impl RunTask {
    async fn handle(self) -> laravel::Result<()> {
        execute(&self.id).await
    }
}

/// Runs the task, then keeps its outcome: Completed, Cancelled when stopped, Failed with the error otherwise.
pub async fn execute(id: &str) -> laravel::Result<()> {
    let start = laravel::now().timestamp().to_string();
    cache::forget(&cancel_key(id)).await?;
    cache::put(&progress_key(id), 0.0, 1.days()).await?;
    let result = work(id, &mut Progress { id: id.to_owned(), shown: 0 }).await;
    let cancelled = cache::get::<bool>(&cancel_key(id)).await?.is_some();
    let (status, error_message) = match result {
        Ok(()) => ("Completed", None),
        Err(_) if cancelled => ("Cancelled", None),
        Err(e) => ("Failed", Some(e.to_string())),
    };
    let outcome = Outcome { start_time_utc: start, end_time_utc: laravel::now().timestamp().to_string(), status: status.to_owned(), error_message };
    // Kept until the next run, as Jellyfin keeps the last result file.
    cache::put(&outcome_key(id), &outcome, 3650.days()).await?;
    cache::forget(&progress_key(id)).await?;
    cache::forget(&cancel_key(id)).await?;
    Ok(())
}

async fn work(id: &str, progress: &mut Progress) -> laravel::Result<()> {
    let config = laravel::config();
    let transcoding = config.section::<Transcoding>();
    match id {
        "CleanActivityLog" => clean_activity_log().await,
        "DeleteCacheFiles" => delete_cache_files(progress).await,
        "CleanLogFiles" => {
            let days = laravel::resolve::<larafin_preferences::Preferences>().await?.section("system").await?["LogFileRetentionDays"].as_u64().unwrap_or(3);
            // The logger rotates its own `laravel.*` files, as Serilog its `log_*` ones Jellyfin leaves alone.
            let unmanaged = |rel: &Path, dir: bool| dir || !rel.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("laravel."));
            sweep(&larafin_maintenance::folder(), days * DAY, unmanaged, progress).await
        }
        "DeleteTranscodeFiles" => delete_transcode_files(progress).await,
        "OptimizeDatabaseTask" if !scan_running().await? => optimize_database().await,
        "RefreshPeople" if !scan_running().await? => refresh_people(config.section::<Tmdb>(), progress).await,
        "KeyframeExtraction" => keyframe_extraction(&transcoding.ffprobe, progress).await,
        "RefreshChapterImages" => refresh_chapter_images(&transcoding.ffmpeg, progress).await,
        "AudioNormalization" => audio_normalization(&transcoding.ffmpeg, progress).await,
        "TaskExtractMediaSegments" => extract_media_segments(progress).await,
        "DownloadSubtitles" => download_subtitles(progress).await,
        "DownloadLyrics" => download_lyrics(progress).await,
        _ => Ok(()),
    }
}

/// Jellyfin skips the database tasks while a library scan runs; they come back at their next trigger.
async fn scan_running() -> laravel::Result<bool> {
    Ok(db::table("jobs").filter(col("payload").contains("ScanLibrary")).count().await? > 0)
}
