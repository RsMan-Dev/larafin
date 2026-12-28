use laravel::config::Section;
use crate::prelude::*;
use laravel::model::update;
use laravel::process::Process;
use laravel::queue::{Queueable, job};
use laravel::str::Uuid;

use crate::config::transcoding::Transcoding;
use crate::jellyfin::api::images::store_bytes;
use crate::models::{Item, LazyJson};

/// A frame at 10 % of the runtime as the Primary image of a video that has none, as Jellyfin's VideoImageProvider does.
#[derive(Queueable)]
pub struct ExtractPrimary {
    pub item_id: Uuid,
}

#[job(timeout = 30.minutes())]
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
        let args: Vec<&std::ffi::OsStr> = head.iter().chain(crate::scan::disc::opening(&file)).chain(&["-i"]).map(|a| a.as_ref())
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
