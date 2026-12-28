use std::ffi::OsStr;
use std::path::Path;

use laravel::config::Section;
use laravel::process::Process;
use laravel::queue::{Queueable, job};
use laravel::str::Uuid;

use crate::config::transcoding::Transcoding;
use crate::models::{Item, Library};

/// Jellyfin's `VideoKinds`: the items whose chapters get images.
pub const VIDEO_KINDS: [&str; 5] = ["Movie", "Episode", "Video", "MusicVideo", "Trailer"];

/// One frame per chapter under `chapters/{item}/{index}.jpg`, when the library has `EnableChapterImageExtraction`.
#[derive(Queueable)]
pub struct ExtractChapterImages {
    pub item_id: Uuid,
}

#[job(timeout = 2.hours())]
impl ExtractChapterImages {
    async fn handle(self, transcoding: Section<Transcoding>) -> laravel::Result<()> {
        extract(self.item_id, &transcoding.ffmpeg).await
    }
}

/// Extracts the missing chapter images of an item; with the option off, the dates of the images already made are cleared.
pub async fn extract(id: Uuid, ffmpeg: &str) -> laravel::Result<()> {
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
    let args: Vec<&OsStr> = head.iter().chain(crate::scan::disc::opening(file)).chain(&["-i"]).map(|a| a.as_ref())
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
