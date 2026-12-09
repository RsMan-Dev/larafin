use laravel::config::Section;
use laravel::model::update;
use laravel::queue::{Queueable, job};
use laravel::str::Uuid;

use crate::config::server::Server;
use crate::config::services::Tmdb;
use crate::config::transcoding::Transcoding;
use crate::jellyfin::api::{metadata, music_providers};
use crate::jellyfin::local_metadata;
use crate::models::{Item, Library, Media, MediaStream, media_file};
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
    /// `MetadataRefreshMode=FullRefresh`: music artists and albums ask their online providers for what they miss.
    #[serde(default)]
    pub full_refresh: bool,
    /// `RegenerateTrickplay`: the seek thumbnails of each video are made again.
    #[serde(default)]
    pub regenerate_trickplay: bool,
}

#[job(timeout = 30.minutes())]
impl RefreshItem {
    async fn handle(self, transcoding: Section<Transcoding>, tmdb: Section<Tmdb>, server: Section<Server>) -> laravel::Result<()> {
        if self.replace_all_metadata && tmdb.key.is_some() {
            if let Err(e) = identify(self.item_id, &tmdb, &server, self.replace_all_images).await {
                tracing::warn!(item = %self.item_id, error = ?e, "TMDB refresh failed");
            }
        }
        if self.replace_all_metadata || self.full_refresh {
            if let Some(item) = Item::find(self.item_id).await?.filter(|i| matches!(i.kind.as_str(), "MusicArtist" | "MusicAlbum")) {
                let language = metadata::language(&server).await?;
                if let Err(e) = music_providers::refresh(item, &language, self.replace_all_metadata, self.replace_all_images).await {
                    tracing::warn!(item = %self.item_id, error = ?e, "music metadata refresh failed");
                }
            }
        }
        let below = Item::query().with(Item::media).filter(Item::id.eq(self.item_id) | Item::parent_id.eq(self.item_id) | Item::series_id.eq(self.item_id) | Item::primary_version_id.eq(self.item_id));
        for mut item in below.get().await?.into_iter().filter(|i| matches!(i.kind.as_str(), "Movie" | "Episode")) {
            let Some(path) = item.path.clone() else { continue };
            let file = media_file(&path)?;
            let options = match item.library_id {
                Some(library) => Library::find(library).await?.and_then(|l| l.options),
                None => None,
            };
            let Ok((mut media, runtime)) = scan::media_of_file(&transcoding.ffprobe, options.as_ref().unwrap_or(&serde_json::Value::Null), &path).await else { continue };
            let old = item.media_data().cloned().unwrap_or_default();
            for uploaded in old.streams.iter().filter(|s| s.uploaded) {
                let index = media.streams.iter().filter_map(|s| s.index).max().map_or(0, |i| i + 1);
                media.streams.push(MediaStream { index: Some(index), ..uploaded.clone() });
            }
            forget_converted_subtitles(&item, &old, &media).await?;
            media.trickplay = old.trickplay.clone();
            media.other_trickplays = old.other_trickplays.clone();
            media.additional_parts = old.additional_parts.clone();
            let (mut runtime, mut size) = (runtime, std::fs::metadata(&file).map(|m| m.len() as i64).ok());
            for part in &old.additional_parts {
                let part = media_file(part)?;
                let Ok(info) = scan::probe(&transcoding.ffprobe, &part, false).await else { continue };
                let (_, seconds) = scan::media_from_probe(&info, "");
                runtime = runtime.zip(seconds).map(|(a, b)| a + b).or(runtime.or(seconds));
                size = size.zip(std::fs::metadata(&part).ok()).map(|(a, m)| a + m.len() as i64);
            }
            update!(item { runtime_seconds: runtime, size: size }).await?;
            item.save_media(media).await?;
            if self.regenerate_trickplay {
                super::GenerateTrickplay { item_id: item.id }.dispatch().await?;
            }
        }
        Item::query().filter(Item::id.eq(self.item_id)).update().refreshed_at(Some(laravel::now().timestamp())).await?;
        local_metadata::save(self.item_id).await;
        Ok(())
    }
}

/// Drops the converted tracks cached by API index (`subtitles/{id}-{index}.{format}`) once the indexes point elsewhere.
async fn forget_converted_subtitles(item: &Item, old: &Media, new: &Media) -> laravel::Result<()> {
    let layout = |m: &Media| m.streams.iter().filter(|s| s.kind == "Subtitle").map(|s| (s.index, s.path.clone(), s.codec.clone())).collect::<Vec<_>>();
    if layout(old) == layout(new) {
        return Ok(());
    }
    let disk = laravel::storage::disk("local")?;
    for index in old.streams.iter().filter(|s| s.kind == "Subtitle").filter_map(|s| s.index) {
        for format in ["vtt", "srt", "ass"] {
            let key = format!("subtitles/{}-{index}.{format}", item.id.simple());
            if disk.exists(&key).await? {
                disk.delete(&key).await?;
            }
        }
    }
    Ok(())
}

/// Applies the TMDB match again when the item has a numeric TMDB id and a kind TMDB knows.
async fn identify(id: Uuid, tmdb: &Tmdb, server: &Server, replace_all_images: bool) -> laravel::Result<()> {
    let Some(mut item) = Item::find(id).await? else { return Ok(()) };
    if item.lock_data {
        return Ok(());
    }
    let Some(path) = metadata::path(&item.kind) else { return Ok(()) };
    let Some(tmdb_id) = item.provider_ids.as_ref().and_then(|p| p.get("Tmdb")).filter(|i| !i.is_empty() && i.chars().all(|c| c.is_ascii_digit())).cloned() else {
        return Ok(());
    };
    let options = match item.library_id {
        Some(library) => Library::find(library).await?.and_then(|l| l.options),
        None => None,
    };
    let language = metadata::library_language(options.as_ref(), server).await?;
    metadata::apply_details(&mut item, tmdb, path, &tmdb_id, language, replace_all_images, false).await
}
