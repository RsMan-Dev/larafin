//! Jellyfin's cleanup jobs: the cache, transcode and log folders, the activity log and the database.

use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, SystemTime};

use laravel::db;
use laravel::time::Timestamp;

use larafin_db::{Activity, Image, Item, Person, User, disk_file};

use crate::task_work::{DAY, Progress};

pub(crate) async fn clean_activity_log() -> laravel::Result<()> {
    let days = laravel::resolve::<larafin_preferences::Preferences>().await?.section("system").await?["ActivityLogRetentionDays"].clone();
    let Some(days) = days.as_i64().filter(|d| *d >= 0) else {
        return Err(laravel::Error::msg(format!("Activity Log Retention days must be at least 0. Currently: {days}")));
    };
    let cutoff = Timestamp::from_second(laravel::now().timestamp().as_second() - days * DAY as i64)?;
    Activity::query().filter(Activity::created_at.lt(cutoff)).delete().await?;
    Ok(())
}

/// Jellyfin's cache folder: converted subtitles, extracted attachments and key frames after 30 days, larafin's temp folders after a day.
pub(crate) async fn delete_cache_files(progress: &mut Progress) -> laravel::Result<()> {
    let cached = |rel: &Path, dir: bool| match rel.components().next().and_then(|c| c.as_os_str().to_str()) {
        Some("attachments") => true,
        Some("subtitles") => !rel.starts_with("subtitles/uploaded"),
        Some("hls-cache") => dir || keyframe_file(rel),
        _ => false,
    };
    sweep(&disk_file("local", "")?, 30 * DAY, cached, progress).await?;
    delete_orphan_images().await?;
    progress.report(90.0).await?;
    let temp = |rel: &Path, _| rel.components().next().and_then(|c| c.as_os_str().to_str()).is_some_and(|c| c.starts_with("larafin-"));
    sweep(&std::env::temp_dir(), DAY, temp, progress).await
}

/// Resized images in the cache whose source changed or is gone (a tag no image has any more), or named the old way.
async fn delete_orphan_images() -> laravel::Result<()> {
    let Ok(entries) = std::fs::read_dir(disk_file("local", "images")?) else { return Ok(()) };
    let mut sources: Vec<Image> = Item::query().filter(!Item::images.is_null()).pluck(Item::images).await?.into_iter().flatten().flat_map(|j| j.value().clone()).collect();
    sources.extend(Person::query().filter(!Person::images.is_null()).pluck(Person::images).await?.into_iter().flatten().flat_map(|j| j.0));
    sources.extend(User::query().pluck(User::image).await?.into_iter().flatten().map(|j| j.value().clone()));
    sources.extend(larafin_item_resources::as_image(&laravel::resolve::<larafin_preferences::Preferences>().await?.section("splashscreen").await?));
    let live: HashSet<String> = sources.iter().map(Image::cache_tag).collect();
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
pub(crate) async fn delete_transcode_files(progress: &mut Progress) -> laravel::Result<()> {
    progress.report(50.0).await?;
    let transcoded = |rel: &Path, dir: bool| (rel.starts_with("hls-cache") && (dir || !keyframe_file(rel))) || rel.starts_with("live-hls");
    sweep(&disk_file("local", "")?, DAY, transcoded, progress).await
}

fn keyframe_file(rel: &Path) -> bool {
    rel.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("keyframes-"))
}

/// Deletes the files under `root` that `pick` takes (relative path, is a folder) and nobody wrote for `age` seconds, then the
/// folders `pick` takes that are left empty, reporting each file as Jellyfin does.
pub(crate) async fn sweep(root: &Path, age: u64, pick: impl Fn(&Path, bool) -> bool, progress: &mut Progress) -> laravel::Result<()> {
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
pub(crate) async fn optimize_database() -> laravel::Result<()> {
    larafin_db::Document::sweep().await?;
    let connection = db::default_connection()?;
    if connection.driver() != db::Driver::Sqlite {
        db::query!(connection, "VACUUM ANALYZE").statement().await?;
        return Ok(());
    }
    db::query!(connection, "PRAGMA wal_checkpoint(TRUNCATE)").statement().await?;
    db::query!(connection, "VACUUM").statement().await?;
    // Statistics taken on an empty library make the planner scan whole tables once it fills up.
    if Item::query().exists().await? {
        larafin_scan::refresh_statistics().await?;
    }
    db::query!(connection, "PRAGMA wal_checkpoint(TRUNCATE)").statement().await?;
    Ok(())
}
