use laravel::config::Section;
use laravel::model::update;
use laravel::queue::{Queueable, job};
use laravel::str::Uuid;

use crate::config::transcoding::Transcoding;
use crate::models::{Item, media_file};
use crate::scan;

/// Probes again the files of an item and of the episodes under it; trickplay and uploaded subtitles stay.
#[derive(Queueable)]
pub struct RefreshItem {
    pub item_id: Uuid,
}

#[job]
impl RefreshItem {
    async fn handle(self, transcoding: Section<Transcoding>) -> laravel::Result<()> {
        let below = Item::query().filter(Item::id.eq(self.item_id) | Item::parent_id.eq(self.item_id) | Item::series_id.eq(self.item_id) | Item::primary_version_id.eq(self.item_id));
        for mut item in below.get().await?.into_iter().filter(|i| matches!(i.kind.as_str(), "Movie" | "Episode")) {
            let Some(path) = item.path.clone() else { continue };
            let file = media_file(&path)?;
            let Ok(info) = scan::probe(&transcoding.ffprobe, &file).await else { continue };
            let ext = path.rsplit_once('.').map(|(_, e)| e.to_lowercase()).unwrap_or_default();
            let (mut media, runtime) = scan::media_from_probe(&info, &ext);
            let old = item.media.clone().unwrap_or_default();
            if let Some(streams) = media["streams"].as_array_mut() {
                streams.extend(old["streams"].as_array().into_iter().flatten().filter(|s| s["uploaded"] == true).cloned());
            }
            if !old["trickplay"].is_null() {
                media["trickplay"] = old["trickplay"].clone();
            }
            let size = std::fs::metadata(&file).map(|m| m.len() as i64).ok();
            update!(item { media: Some(media), runtime_seconds: runtime, size: size }).await?;
        }
        Ok(())
    }
}

