use laravel::config::Section;
use laravel::model::update;
use laravel::queue::{Queueable, job};
use laravel::str::Uuid;
use serde_json::{Map, Value};

use crate::config::server::Server;
use crate::config::services::Tmdb;
use crate::config::transcoding::Transcoding;
use crate::extensions::calls;
use crate::jellyfin::api::edit::sync_genres;
use crate::jellyfin::api::{metadata, music_providers};
use crate::jellyfin::local_metadata;
use crate::models::{Item, LazyJson, Library, Media, MediaStream, media_file};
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
    /// From the API: each item below has its own job, as Jellyfin's `Folder.ValidateChildren` refreshes them.
    #[serde(default)]
    pub alone: bool,
}

#[job(timeout = 30.minutes())]
impl RefreshItem {
    // The provider, scan and save futures are boxed: inline, they made this job's future about 230 KB.
    async fn handle(self, transcoding: Section<Transcoding>, tmdb: Section<Tmdb>, server: Section<Server>) -> laravel::Result<()> {
        if self.replace_all_metadata {
            clear_tags_and_studios(self.item_id).await?;
        }
        // Without `replace_all_metadata`, a missing picture (or a frame in its place) still comes from TMDB; the item's fields stay.
        let pictures = !self.replace_all_metadata && (self.replace_all_images || Item::find(self.item_id).await?.is_some_and(|i| !i.has_picture("Primary")));
        if (self.replace_all_metadata || pictures)
            && let Err(e) = Box::pin(identify(self.item_id, &tmdb, &server, self.replace_all_images, pictures)).await {
                tracing::warn!(item = %self.item_id, error = ?e, "TMDB refresh failed");
            }
        if (self.replace_all_metadata || self.full_refresh)
            && let Some(item) = Item::find(self.item_id).await?.filter(|i| matches!(i.kind.as_str(), "MusicArtist" | "MusicAlbum")) {
                let language = metadata::language(&server).await?;
                if let Err(e) = Box::pin(music_providers::refresh(item, &language, self.replace_all_metadata, self.replace_all_images)).await {
                    tracing::warn!(item = %self.item_id, error = ?e, "music metadata refresh failed");
                }
            }
        laravel::task::spawn(from_extensions(self.item_id)).await??;
        let id = self.item_id;
        let below = Item::query().with(Item::media).filter(Item::id.eq(id) | Item::parent_id.eq(id) | Item::series_id.eq(id) | Item::primary_version_id.eq(id));
        for mut item in below.get().await?.into_iter().filter(|i| matches!(i.kind.as_str(), "Movie" | "Episode") && (!self.alone || i.id == self.item_id)) {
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
            let whole = match item.disc() {
                Some(_) => Some(larafin_disc::size(&crate::models::disk_file("media", &path)?)),
                None => std::fs::metadata(&file).map(|m| m.len() as i64).ok(),
            };
            let (mut runtime, mut size) = (runtime, whole);
            for part in &old.additional_parts {
                let part = media_file(part)?;
                let Ok(info) = scan::probe(&transcoding.ffprobe, &part, false).await else { continue };
                let (_, seconds) = scan::media_from_probe(&info, "");
                runtime = runtime.zip(seconds).map(|(a, b)| a + b).or(runtime.or(seconds));
                size = size.zip(std::fs::metadata(&part).ok()).map(|(a, m)| a + m.len() as i64);
            }
            update!(item { runtime_seconds: runtime, size: size }).await?;
            Box::pin(item.save_media(media)).await?;
            if self.regenerate_trickplay {
                super::GenerateTrickplay { item_id: item.id }.dispatch().await?;
            }
        }
        Item::query().filter(Item::id.eq(self.item_id)).update().refreshed_at(Some(laravel::now().timestamp())).await?;
        Box::pin(local_metadata::save(self.item_id)).await;
        Ok(())
    }
}

/// `ReplaceAllMetadata` empties the tags and studios that are not locked, so the providers and extensions write them again.
async fn clear_tags_and_studios(id: Uuid) -> laravel::Result<()> {
    let Some(mut item) = Item::find(id).await? else { return Ok(()) };
    if !item.locked("Tags") {
        item.update().tags(Some(LazyJson::from(Vec::<String>::new()))).await?;
    }
    if !item.locked("Studios") {
        item.update().studios(Some(LazyJson::from(Vec::<String>::new()))).await?;
    }
    Ok(())
}

/// `metadata`: the fields and images the extensions give the item, after the providers.
async fn from_extensions(id: Uuid) -> laravel::Result<()> {
    let Some(mut item) = Item::find(id).await? else { return Ok(()) };
    for (extension, fields) in calls::item_metadata(&item).await {
        let written = merge_metadata(&mut item, &fields).await?;
        if written.is_empty() {
            tracing::debug!(extension, item = %id, "extension wrote no field");
        } else {
            tracing::info!(extension, item = %id, fields = ?written, "extension wrote fields");
        }
    }
    for image in calls::item_images(&item).await {
        if !item.has_picture(&image.kind) && let Err(e) = metadata::download_from_extension(&mut item, &image.kind, &image.url).await {
            tracing::warn!(item = %id, error = ?e, "extension image not saved");
        }
    }
    Ok(())
}

/// Writes the fields an extension gave, Jellyfin's names, and returns the ones written. A field the item locks (`LockData` locks all),
/// an unknown one, and a field the item already has stay; provider ids only add the ones the item lacks.
pub async fn merge_metadata(item: &mut Item, fields: &Map<String, Value>) -> laravel::Result<Vec<String>> {
    let texts = |value: &Value| -> Vec<String> { value.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect() };
    let blank = |text: &Option<String>| text.as_deref().is_none_or(str::is_empty);
    let mut written = Vec::new();
    for (key, value) in fields {
        if item.locked(key) {
            continue;
        }
        let empty = match key.as_str() {
            "Name" => item.name.is_empty(),
            "Overview" => blank(&item.overview),
            "Status" => blank(&item.status),
            "PremiereDate" => item.premiere_date.is_none(),
            "EndDate" => item.end_date.is_none(),
            "OriginalTitle" => blank(&item.original_title),
            "OfficialRating" => blank(&item.official_rating),
            "CommunityRating" => item.community_rating.is_none(),
            "CriticRating" => item.critic_rating.is_none(),
            "ProductionYear" => item.year.is_none(),
            "Genres" => value.as_array().is_some_and(|a| !a.is_empty()) && item.genres().get().await?.is_empty(),
            "Tags" => value.as_array().is_some_and(|a| !a.is_empty()) && item.tags.as_ref().is_none_or(|t| t.value().is_empty()),
            "Studios" => value.as_array().is_some_and(|a| !a.is_empty()) && item.studios.as_ref().is_none_or(|s| s.value().is_empty()),
            "ProviderIds" => true,
            _ => false,
        };
        if !empty {
            continue;
        }
        match key.as_str() {
            "Name" => {
                if let Some(name) = value.as_str().filter(|n| !n.trim().is_empty()) {
                    item.update().name(name.to_owned()).await?
                }
            }
            "Overview" => item.update().overview(value.as_str().map(str::to_owned)).await?,
            "Status" => item.update().status(value.as_str().map(str::to_owned)).await?,
            "PremiereDate" => item.update().premiere_date(value.as_str().and_then(|t| t.get(..10)?.parse::<laravel::time::civil::Date>().ok())).await?,
            "EndDate" => item.update().end_date(value.as_str().and_then(|t| t.get(..10)?.parse::<laravel::time::civil::Date>().ok())).await?,
            "OriginalTitle" => item.update().original_title(value.as_str().map(str::to_owned)).await?,
            "OfficialRating" => item.update().official_rating(value.as_str().map(str::to_owned)).await?,
            "CommunityRating" => item.update().community_rating(value.as_f64()).await?,
            "CriticRating" => item.update().critic_rating(value.as_f64()).await?,
            "ProductionYear" => item.update().year(value.as_i64().and_then(|y| i32::try_from(y).ok())).await?,
            "Genres" => sync_genres(item, &texts(value)).await?,
            "Tags" => item.update().tags(Some(LazyJson::from(texts(value)))).await?,
            "Studios" => {
                let names: Vec<String> = value.as_array().into_iter().flatten().filter_map(|s| s["Name"].as_str().map(str::to_owned)).collect();
                item.update().studios(Some(LazyJson::from(names))).await?
            }
            "ProviderIds" => {
                let mut ids = item.provider_ids.clone().map(|p| p.value().clone()).unwrap_or_default();
                let before = ids.len();
                for (k, v) in value.as_object().into_iter().flatten() {
                    if let Some(v) = v.as_str() {
                        ids.entry(k.clone()).or_insert_with(|| v.to_owned());
                    }
                }
                if ids.len() == before {
                    continue;
                }
                item.update().provider_ids(Some(LazyJson::from(ids))).await?
            }
            _ => {}
        }
        written.push(key.clone());
    }
    Ok(written)
}

/// Drops the extracted tracks (`hls-cache/{id}/subtitles`) once the subtitle streams changed.
async fn forget_converted_subtitles(item: &Item, old: &Media, new: &Media) -> laravel::Result<()> {
    let layout = |m: &Media| m.streams.iter().filter(|s| s.kind == "Subtitle").map(|s| (s.index, s.path.clone(), s.codec.clone())).collect::<Vec<_>>();
    if layout(old) == layout(new) {
        return Ok(());
    }
    laravel::storage::disk("local")?.delete_directory(&format!("hls-cache/{}/subtitles", item.id.simple())).await
}

/// Applies the TMDB match again when the item has a numeric TMDB id and a kind TMDB knows; with `keep`, the item's own values win.
async fn identify(id: Uuid, tmdb: &Tmdb, server: &Server, replace_all_images: bool, keep: bool) -> laravel::Result<()> {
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
    metadata::apply_details(&mut item, tmdb, path, &tmdb_id, language, replace_all_images, keep).await
}
