//! The work of Jellyfin's scheduled tasks that larafin runs through `RunTask`, with progress, cancellation and last result.

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, SystemTime};

use laravel::cache;
use laravel::db::{self, col};
use laravel::model::update;
use crate::prelude::*;
use laravel::process::Process;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::config::server::Server;
use crate::jobs::chapter_images::{self, VIDEO_KINDS};
use crate::config::services::Tmdb;
use crate::config::transcoding::Transcoding;
use crate::jellyfin::api::dashboard::section;
use crate::jellyfin::api::{maintenance, metadata};
use crate::jellyfin::resources;
use crate::jobs::task_downloads::{download_lyrics, download_subtitles};
use crate::models::{Activity, Image, Item, Library, Person, User, disk_file};
use crate::scan::naming::video::is_video_file;

const DAY: u64 = 86_400;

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

pub fn progress_key(id: &str) -> String {
    format!("task:{id}:progress")
}

pub fn cancel_key(id: &str) -> String {
    format!("task:{id}:cancel")
}

pub fn outcome_key(id: &str) -> String {
    format!("task:{id}:outcome")
}

/// Held while a playback reports, and shortly after its last report.
const WATCHED: &str = "tasks:watched";
/// The longest a task waits for the playbacks to end before each of its items: a report left behind must not block it for good.
const LONGEST_WAIT: Duration = Duration::from_secs(6 * 3600);

/// A playback reports: the scheduled tasks wait.
pub async fn note_playback() -> laravel::Result<()> {
    cache::put(WATCHED, true, 2.minutes()).await
}

/// Whether someone watches something now, on any device.
pub async fn watched() -> laravel::Result<bool> {
    cache::has(WATCHED).await
}

/// Shares the percentage with the API whenever its whole part moves; a cancelled task stops at its next report.
pub struct Progress {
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
    let (server, transcoding) = (config.section::<Server>(), config.section::<Transcoding>());
    match id {
        "CleanActivityLog" => clean_activity_log(server).await,
        "DeleteCacheFiles" => delete_cache_files(server, progress).await,
        "CleanLogFiles" => {
            let days = section("system", server).await?["LogFileRetentionDays"].as_u64().unwrap_or(3);
            // The logger rotates its own `laravel.*` files, as Serilog its `log_*` ones Jellyfin leaves alone.
            let unmanaged = |rel: &Path, dir: bool| dir || !rel.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("laravel."));
            sweep(&maintenance::folder(), days * DAY, unmanaged, progress).await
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

async fn clean_activity_log(server: &Server) -> laravel::Result<()> {
    let days = section("system", server).await?["ActivityLogRetentionDays"].clone();
    let Some(days) = days.as_i64().filter(|d| *d >= 0) else {
        return Err(laravel::Error::msg(format!("Activity Log Retention days must be at least 0. Currently: {days}")));
    };
    let cutoff = Timestamp::from_second(laravel::now().timestamp().as_second() - days * DAY as i64)?;
    Activity::query().filter(Activity::created_at.lt(cutoff)).delete().await?;
    Ok(())
}

/// Jellyfin's cache folder: converted subtitles, extracted attachments and key frames after 30 days, larafin's temp folders after a day.
async fn delete_cache_files(server: &Server, progress: &mut Progress) -> laravel::Result<()> {
    let cached = |rel: &Path, dir: bool| match rel.components().next().and_then(|c| c.as_os_str().to_str()) {
        Some("attachments") => true,
        Some("subtitles") => !rel.starts_with("subtitles/uploaded"),
        Some("hls-cache") => dir || keyframe_file(rel),
        _ => false,
    };
    sweep(&disk_file("local", "")?, 30 * DAY, cached, progress).await?;
    delete_orphan_images(server).await?;
    progress.report(90.0).await?;
    let temp = |rel: &Path, _| rel.components().next().and_then(|c| c.as_os_str().to_str()).is_some_and(|c| c.starts_with("larafin-"));
    sweep(&std::env::temp_dir(), DAY, temp, progress).await
}

/// Resized images in the cache whose source changed or is gone (a tag no image has any more), or named the old way.
async fn delete_orphan_images(server: &Server) -> laravel::Result<()> {
    let Ok(entries) = std::fs::read_dir(disk_file("local", "images")?) else { return Ok(()) };
    let mut sources: Vec<Image> = Item::query().filter(!Item::images.is_null()).pluck(Item::images).await?.into_iter().flatten().flat_map(|j| j.value().clone()).collect();
    sources.extend(Person::query().filter(!Person::images.is_null()).pluck(Person::images).await?.into_iter().flatten().flat_map(|j| j.0));
    sources.extend(User::query().pluck(User::image).await?.into_iter().flatten().map(|j| j.value().clone()));
    sources.extend(resources::as_image(&section("splashscreen", server).await?));
    let live: HashSet<String> = sources.iter().map(resources::image_tag).collect();
    // Only `{tag}-…` files are cache: `uploads/` holds originals; a file written in the last hour may be a source not yet saved.
    let hour_ago = SystemTime::now() - Duration::from_secs(3600);
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some((tag, size)) = name.to_str().and_then(|n| n.split_once('-')) else { continue };
        let cache = tag.len() == 32 && tag.bytes().all(|b| b.is_ascii_hexdigit()) && entry.file_type().is_ok_and(|t| t.is_file());
        let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < hour_ago);
        // Before the `box` names the cache was keyed by the output size, which the URL alone cannot find.
        if cache && old && (!live.contains(tag) || !size.starts_with("box")) {
            // A file another process removed meanwhile is gone either way.
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(())
}

/// Jellyfin's transcode folder: larafin's HLS segments and live HLS files after a day.
async fn delete_transcode_files(progress: &mut Progress) -> laravel::Result<()> {
    progress.report(50.0).await?;
    let transcoded = |rel: &Path, dir: bool| (rel.starts_with("hls-cache") && (dir || !keyframe_file(rel))) || rel.starts_with("live-hls");
    sweep(&disk_file("local", "")?, DAY, transcoded, progress).await
}

fn keyframe_file(rel: &Path) -> bool {
    rel.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("keyframes-"))
}

/// Deletes the files under `root` that `pick` takes (relative path, is a folder) and nobody wrote for `age` seconds, then the
/// folders `pick` takes that are left empty, reporting each file as Jellyfin does.
async fn sweep(root: &Path, age: u64, pick: impl Fn(&Path, bool) -> bool, progress: &mut Progress) -> laravel::Result<()> {
    let cutoff = SystemTime::now() - Duration::from_secs(age);
    let mut files = Vec::new();
    collect(root, Path::new(""), &pick, &mut files);
    files.retain(|f| std::fs::metadata(root.join(f)).and_then(|m| m.modified()).is_ok_and(|t| t < cutoff));
    let count = files.len();
    for (index, file) in files.iter().enumerate() {
        progress.report(100.0 * index as f64 / count as f64).await?;
        // A file another process removed meanwhile is gone either way.
        let _ = std::fs::remove_file(root.join(file));
    }
    remove_empty(root, Path::new(""), &pick);
    progress.report(100.0).await
}

fn collect(root: &Path, rel: &Path, pick: &impl Fn(&Path, bool) -> bool, out: &mut Vec<std::path::PathBuf>) {
    for entry in std::fs::read_dir(root.join(rel)).into_iter().flatten().flatten() {
        let path = rel.join(entry.file_name());
        let Ok(kind) = entry.file_type() else { continue };
        if !pick(&path, kind.is_dir()) {
            continue;
        }
        if kind.is_dir() {
            collect(root, &path, pick, out);
        } else if kind.is_file() {
            out.push(path);
        }
    }
}

/// Removes, deepest first, the empty folders under `rel` that `pick` takes; `root` itself stays.
fn remove_empty(root: &Path, rel: &Path, pick: &impl Fn(&Path, bool) -> bool) {
    for entry in std::fs::read_dir(root.join(rel)).into_iter().flatten().flatten() {
        let path = rel.join(entry.file_name());
        if entry.file_type().is_ok_and(|k| k.is_dir()) && pick(&path, true) {
            remove_empty(root, &path, pick);
            // Fails, as wanted, while the folder still holds something.
            let _ = std::fs::remove_dir(root.join(&path));
        }
    }
}

/// SQLite as Jellyfin's provider: checkpoint, VACUUM, fresh statistics once items exist; Postgres: VACUUM ANALYZE.
async fn optimize_database() -> laravel::Result<()> {
    crate::models::Document::sweep().await?;
    let connection = db::default_connection()?;
    if connection.driver() != db::Driver::Sqlite {
        db::query!(connection, "VACUUM ANALYZE").statement().await?;
        return Ok(());
    }
    db::query!(connection, "PRAGMA wal_checkpoint(TRUNCATE)").statement().await?;
    db::query!(connection, "VACUUM").statement().await?;
    // Statistics taken on an empty library make the planner scan whole tables once it fills up.
    if Item::query().exists().await? {
        crate::scan::refresh_statistics().await?;
    }
    db::query!(connection, "PRAGMA wal_checkpoint(TRUNCATE)").statement().await?;
    Ok(())
}

/// Drops the people no item credits any more, then asks TMDB a photo for those without one.
async fn refresh_people(tmdb: &Tmdb, progress: &mut Progress) -> laravel::Result<()> {
    // Credits go with their item (foreign key) and people are one row per name, so orphans are all Jellyfin's first pass leaves.
    let credited = || Person::id.is_not_in(db::table("item_person").select(["person_id"]));
    let orphans = Person::query().filter(credited()).get().await?;
    Person::query().filter(credited()).delete().await?;
    laravel::search::sync(&orphans).await?;
    progress.report(66.0).await?;
    // shortcut: no refresh date is kept, so a person TMDB has no photo for is asked again each run (weekly); add one if TMDB complains.
    let mut missing = Person::query().filter(Person::images.is_null()).get().await?;
    let count = missing.len();
    for (index, person) in missing.iter_mut().enumerate() {
        if let Err(e) = metadata::person_photo(person, tmdb).await {
            tracing::warn!(person = person.name, error = ?e, "TMDB person photo failed");
        }
        progress.report(66.0 + 34.0 * (index + 1) as f64 / count as f64).await?;
    }
    Ok(())
}

/// Reads ahead the key frames HLS cuts copied video on, for every movie and episode file.
async fn keyframe_extraction(ffprobe: &str, progress: &mut Progress) -> laravel::Result<()> {
    let videos = Item::query().filter(Item::kind.is_in(["Movie", "MusicVideo", "Video", "Episode"]) & Item::path.is_not_null()).get().await?;
    let count = videos.len();
    for (index, video) in videos.iter().enumerate() {
        // As Jellyfin, a Matroska index stands for the probe: only unindexed files are read ahead.
        let file = video.local_path().ok().filter(|f| video.path.as_deref().is_some_and(is_video_file) && f.is_file());
        if let Some(file) = file
            && !crate::hls::indexed(&file).await
            && let Err(e) = crate::hls::keyframes(ffprobe, video).await
        {
            tracing::warn!(item = %video.id, error = ?e, "key frame extraction failed");
        }
        progress.report(100.0 * (index + 1) as f64 / count as f64).await?;
    }
    Ok(())
}

/// Extracts the chapter images of the videos in the libraries with `EnableChapterImageExtraction`; a video that fails
/// is kept under `chapter-failures:{id}` in the cache, as Jellyfin's `chapter-failures.txt`, and the run goes on.
async fn refresh_chapter_images(ffmpeg: &str, progress: &mut Progress) -> laravel::Result<()> {
    let enabled: Vec<_> = Library::query().get().await?.into_iter()
        .filter(|l| l.options.as_ref().is_some_and(|o| o["EnableChapterImageExtraction"].as_bool() == Some(true))).map(|l| l.id).collect();
    let videos = Item::query().filter(Item::kind.is_in(VIDEO_KINDS) & Item::path.is_not_null() & Item::library_id.is_in(enabled)).get().await?;
    let count = videos.len();
    for (index, video) in videos.iter().enumerate() {
        let key = format!("chapter-failures:{}", video.id);
        match chapter_images::extract(video.id, ffmpeg).await {
            Ok(()) => {
                cache::forget(&key).await?;
            }
            Err(e) => {
                tracing::warn!(item = %video.id, error = ?e, "chapter image extraction failed");
                cache::put(&key, e.to_string(), 3650.days()).await?;
            }
        }
        progress.report(100.0 * (index + 1) as f64 / count as f64).await?;
    }
    Ok(())
}

/// Asks the extensions with the `segments` hook for each video's intro, credits...
async fn extract_media_segments(progress: &mut Progress) -> laravel::Result<()> {
    if crate::extensions::with_hook("segments").is_empty() {
        return Ok(());
    }
    let videos = Item::query().filter(Item::kind.is_in(["Movie", "MusicVideo", "Video", "Episode"]) & Item::path.is_not_null()).get().await?;
    let count = videos.len();
    for (index, video) in videos.iter().enumerate() {
        crate::extensions::calls::detect_segments(video).await?;
        progress.report(100.0 * (index + 1) as f64 / count as f64).await?;
    }
    Ok(())
}

/// In the libraries with `EnableLUFSScan`, measures the loudness of the albums (of more than one track) and tracks
/// that have no gain; the gain kept is Jellyfin's `-18 - LUFS`. Each library's share goes half to albums, half to tracks.
async fn audio_normalization(ffmpeg: &str, progress: &mut Progress) -> laravel::Result<()> {
    let libraries: Vec<Library> = Library::query().get().await?.into_iter().filter(|l| l.options.as_ref().is_some_and(|o| o["EnableLUFSScan"].as_bool() == Some(true))).collect();
    let share = 100.0 / libraries.len() as f64;
    for (n, library) in libraries.iter().enumerate() {
        let start = share * n as f64;
        let missing = |kind: &str| Item::query().filter(Item::library_id.eq(library.id) & Item::kind.eq(kind.to_owned()) & Item::normalization_gain.is_null());
        let albums = missing("MusicAlbum").get().await?;
        for (index, album) in albums.iter().enumerate() {
            let tracks: Vec<_> = Item::query().filter(Item::parent_id.eq(album.id) & Item::kind.eq("Audio")).get().await?.iter().filter_map(|t| t.local_path().ok()).collect();
            if tracks.len() > 1 {
                let list = std::env::temp_dir().join(format!("larafin-{}.concat", album.id.simple()));
                std::fs::write(&list, tracks.iter().map(|t| format!("file '{}'\n", t.display().to_string().replace('\'', r"'\''"))).collect::<String>())?;
                let lufs = loudness(ffmpeg, &["-f", "concat", "-safe", "0", "-i"], &list).await;
                let _ = std::fs::remove_file(&list);
                save_gain(album.clone(), lufs).await?;
            }
            progress.report(start + share / 2.0 * (index + 1) as f64 / albums.len() as f64).await?;
        }
        let tracks = missing("Audio").get().await?;
        for (index, track) in tracks.iter().enumerate() {
            if let Ok(file) = track.local_path() {
                save_gain(track.clone(), loudness(ffmpeg, &["-i"], &file).await).await?;
            }
            progress.report(start + share / 2.0 * (1.0 + (index + 1) as f64 / tracks.len() as f64)).await?;
        }
    }
    progress.report(100.0).await
}

async fn save_gain(mut item: Item, lufs: Option<f64>) -> laravel::Result<()> {
    if let Some(lufs) = lufs {
        update!(item { normalization_gain: Some(-18.0 - lufs) }).await?;
    }
    Ok(())
}

/// The integrated loudness ffmpeg's ebur128 filter prints in its summary; None when ffmpeg fails or prints none.
async fn loudness(ffmpeg: &str, input: &[&str], file: &Path) -> Option<f64> {
    let mut args: Vec<std::ffi::OsString> = [ffmpeg, "-hide_banner"].iter().chain(input).map(Into::into).collect();
    args.push(file.into());
    args.extend(["-af", "ebur128=framelog=verbose", "-f", "null", "-"].map(Into::into));
    let run = Process::new(args).timeout(1.hours()).run().await.ok()?;
    integrated_lufs(&run.error_output())
}

/// Jellyfin's `^\s+I:\s+(.*?)\s+LUFS`: the summary line, indented, unlike the per-frame lines.
fn integrated_lufs(log: &str) -> Option<f64> {
    log.lines().filter(|l| l.starts_with(char::is_whitespace)).find_map(|l| l.trim_start().strip_prefix("I:")?.trim_start().split_once(" LUFS")?.0.trim().parse().ok())
}

#[cfg(test)]
mod tests {
    #[test]
    fn integrated_lufs_is_read_from_the_summary() {
        let log = "[Parsed_ebur128_0 @ 0x1] t: 0.1 TARGET:-23 LUFS M: -20.0 S:-120.7 I: -19.0 LUFS\n  Integrated loudness:\n    I:         -14.2 LUFS\n    Threshold: -24.5 LUFS\n";
        assert_eq!(super::integrated_lufs(log), Some(-14.2));
        assert_eq!(super::integrated_lufs("nothing"), None);
    }
}
