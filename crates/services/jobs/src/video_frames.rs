//! Frames taken from a video as images: the Primary picture of a video that has none, and one picture per chapter.

use std::ffi::OsStr;
use std::path::Path;

use laravel::config::Section;
use laravel::model::update;
use laravel::prelude::*;
use laravel::process::Process;
use laravel::queue::{Queueable, job};
use laravel::str::Uuid;

use larafin_db::{Item, LazyJson, Library};
use larafin_images::store_bytes;
use larafin_settings::Transcoding;

/// A frame at 10 % of the runtime as the Primary image of a video that has none, as Jellyfin's VideoImageProvider does.
#[derive(Queueable)]
pub struct ExtractPrimary {
    pub item_id: Uuid,
}

#[job(name = "app::jobs::extract_primary::ExtractPrimary", timeout = 30.minutes())]
impl ExtractPrimary {
    async fn handle(self, transcoding: Section<Transcoding>) -> laravel::Result<()> {
        let Some(item) = Item::find(self.item_id).await? else { return Ok(()) };
        if !matches!(item.kind.as_str(), "Movie" | "Episode" | "Video") || item.images.as_deref().is_some_and(|l| l.iter().any(|i| i.kind == "Primary")) {
            return Ok(());
        }
        let Ok(file) = item.local_path() else { return Ok(()) };
        let instant = (f64::from(item.runtime_seconds.unwrap_or(0)) * 0.1).to_string();
        let dir = std::env::temp_dir().join(format!("larafin-primary-{}", laravel::str::uuid().simple()));
        std::fs::create_dir_all(&dir)?;
        let out = dir.join("primary.jpg");
        let head = [transcoding.ffmpeg.as_str(), "-nostdin", "-v", "error", "-ss", instant.as_str()];
        let tail = ["-frames:v", "1", "-an", "-sn", "-q:v", "3"];
        let args: Vec<&std::ffi::OsStr> = head.iter().chain(larafin_disc::opening(&file)).chain(&["-i"]).map(|a| a.as_ref())
            .chain([file.as_os_str()])
            .chain(tail.iter().map(|a| a.as_ref()))
            .chain([out.as_os_str()])
            .collect();
        // A clip shorter than the instant makes ffmpeg fail: that is no frame, not an error.
        let _ = Process::new(args).timeout(2.minutes()).run().await;
        let bytes = std::fs::read(&out);
        std::fs::remove_dir_all(&dir)?;
        let Ok(bytes) = bytes else { return Ok(()) };
        // The item may have gained a picture meanwhile (a provider, a scan): its list is read again, not the stale one.
        let Some(mut item) = Item::find(self.item_id).await? else { return Ok(()) };
        if item.images.as_deref().is_some_and(|l| l.iter().any(|i| i.kind == "Primary")) {
            return Ok(());
        }
        let mut entry = store_bytes(bytes, "Primary", &item.id.simple().to_string()).await?;
        entry.extracted = true;
        let mut images = item.images.as_deref().cloned().unwrap_or_default();
        images.insert(0, entry);
        update!(item { images: Some(LazyJson::from(images)) }).await?;
        Ok(())
    }
}

/// Jellyfin's `VideoKinds`: the items whose chapters get images.
pub(crate) const VIDEO_KINDS: [&str; 5] = ["Movie", "Episode", "Video", "MusicVideo", "Trailer"];

/// One frame per chapter under `chapters/{item}/{index}.jpg`, when the library has `EnableChapterImageExtraction`.
#[derive(Queueable)]
pub struct ExtractChapterImages {
    pub item_id: Uuid,
}

#[job(name = "app::jobs::chapter_images::ExtractChapterImages", timeout = 2.hours())]
impl ExtractChapterImages {
    async fn handle(self, transcoding: Section<Transcoding>) -> laravel::Result<()> {
        extract(self.item_id, &transcoding.ffmpeg).await
    }
}

/// Extracts the missing chapter images of an item; with the option off, the dates of the images already made are cleared.
pub(crate) async fn extract(id: Uuid, ffmpeg: &str) -> laravel::Result<()> {
    let Some(mut item) = Item::query().with(Item::media).filter(Item::id.eq(id)).first().await? else { return Ok(()) };
    let mut media = item.media_data().cloned().unwrap_or_default();
    let enabled = match item.library_id {
        Some(library) => Library::find(library).await?.is_some_and(|l| l.options.as_ref().is_some_and(|o| o["EnableChapterImageExtraction"].as_bool() == Some(true))),
        None => false,
    };
    if !enabled {
        if media.chapters.iter().any(|c| c.image_date.is_some()) {
            media.chapters.iter_mut().for_each(|c| c.image_date = None);
            item.save_media(media).await?;
        }
        return Ok(());
    }
    let has_video = media.streams.iter().any(|s| s.kind == "Video");
    let Some(runtime) = item.runtime_seconds.filter(|r| *r > 0).map(f64::from) else { return Ok(()) };
    if !VIDEO_KINDS.contains(&item.kind.as_str()) || !has_video || media.chapters.is_empty() || runtime / (media.chapters.len() as f64) < 1.0 {
        return Ok(());
    }
    let file = item.local_path()?;
    let mut result = Ok(());
    for index in 0..media.chapters.len() {
        let chapter = &media.chapters[index];
        if chapter.image_date.is_some() || chapter.start_seconds >= runtime {
            continue;
        }
        // The chapter at 0 s is seen 15 s in, to skip a black first frame.
        let seek = if chapter.start_seconds > 0.0 { chapter.start_seconds } else { 15f64.min(runtime) };
        result = frame(ffmpeg, &file, seek, &format!("chapters/{}/{index}.jpg", item.id.simple())).await;
        if result.is_err() {
            break;
        }
        media.chapters[index].image_date = Some(laravel::now().timestamp().as_second());
    }
    item.save_media(media).await?;
    result
}

/// One JPEG frame at `seek` seconds, written to `key` on the local disk.
async fn frame(ffmpeg: &str, file: &Path, seek: f64, key: &str) -> laravel::Result<()> {
    let out = std::env::temp_dir().join(format!("larafin-chapter-{}.jpg", laravel::str::uuid().simple()));
    let seek = format!("{seek:.3}");
    let head = [ffmpeg, "-nostdin", "-v", "error", "-ss", seek.as_str()];
    let tail = ["-frames:v", "1", "-an", "-sn", "-q:v", "4"];
    let args: Vec<&OsStr> = head.iter().chain(larafin_disc::opening(file)).chain(&["-i"]).map(|a| a.as_ref())
        .chain([file.as_os_str()])
        .chain(tail.iter().map(|a| a.as_ref()))
        .chain([out.as_os_str()])
        .collect();
    let made = Process::new(args).timeout(std::time::Duration::from_secs(300)).run().await.and_then(|r| Ok(r.ensure_successful()?));
    let bytes = std::fs::read(&out);
    std::fs::remove_file(&out).ok();
    made?;
    laravel::storage::disk("local")?.put(key, bytes?).await?;
    Ok(())
}
