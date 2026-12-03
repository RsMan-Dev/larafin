use laravel::config::Section;
use laravel::model::update;
use laravel::queue::{Queueable, job};
use laravel::str::Uuid;

use crate::config::server::Server;
use crate::config::services::Tmdb;
use crate::config::transcoding::Transcoding;
use crate::jellyfin::api::metadata;
use crate::models::{Item, media_file};
use crate::scan;

/// Probes again the files of an item and of the episodes under it; trickplay and uploaded subtitles stay.
/// With `replace_all_metadata`, the item's TMDB match is asked again first; a TMDB error only logs.
/// `replace_all_images` re-downloads the TMDB images and photos; otherwise only the missing ones are fetched.
#[derive(Queueable)]
pub struct RefreshItem {
    pub item_id: Uuid,
    pub replace_all_metadata: bool,
    #[serde(default)]
    pub replace_all_images: bool,
}

#[job]
impl RefreshItem {
    async fn handle(self, transcoding: Section<Transcoding>, tmdb: Section<Tmdb>, server: Section<Server>) -> laravel::Result<()> {
        if self.replace_all_metadata && tmdb.key.is_some() {
            if let Err(e) = identify(self.item_id, &tmdb, &server, self.replace_all_images).await {
                tracing::warn!(item = %self.item_id, error = ?e, "TMDB refresh failed");
            }
        }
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
            if !old["additional_parts"].is_null() {
                media["additional_parts"] = old["additional_parts"].clone();
            }
            let (mut runtime, mut size) = (runtime, std::fs::metadata(&file).map(|m| m.len() as i64).ok());
            for part in old["additional_parts"].as_array().into_iter().flatten().filter_map(|p| p.as_str()) {
                let part = media_file(part)?;
                let Ok(info) = scan::probe(&transcoding.ffprobe, &part).await else { continue };
                let (_, seconds) = scan::media_from_probe(&info, "");
                runtime = runtime.zip(seconds).map(|(a, b)| a + b).or(runtime.or(seconds));
                size = size.zip(std::fs::metadata(&part).ok()).map(|(a, m)| a + m.len() as i64);
            }
            update!(item { media: Some(media), runtime_seconds: runtime, size: size }).await?;
        }
        Ok(())
    }
}

/// Applies the TMDB match again when the item has a numeric TMDB id and a kind TMDB knows.
async fn identify(id: Uuid, tmdb: &Tmdb, server: &Server, replace_all_images: bool) -> laravel::Result<()> {
    let Some(mut item) = Item::find(id).await? else { return Ok(()) };
    let Some(path) = metadata::path(&item.kind) else { return Ok(()) };
    let Some(tmdb_id) = item.provider_ids.as_ref().and_then(|p| p["Tmdb"].as_str()).filter(|i| !i.is_empty() && i.chars().all(|c| c.is_ascii_digit())).map(str::to_owned) else {
        return Ok(());
    };
    let language = metadata::language(server).await?;
    metadata::apply_details(&mut item, tmdb, path, &tmdb_id, language, replace_all_images).await
}
