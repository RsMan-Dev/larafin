//! The lyrics of a track: written beside the track or on the local disk, listed as a Lyric stream, and read back for the player.

use std::path::Path;

use laravel::storage;

use larafin_db::{Item, Library};

/// Writes lyrics beside the track when its library saves them with media, else on the local disk, then lists the Lyric stream.
pub async fn save_lyrics(item: Item, ext: &str, body: &[u8]) -> laravel::Result<()> {
    if !beside_track(&item, ext, body).await? {
        storage::disk("local")?.put(&format!("lyrics/{}.{ext}", item.id.simple()), body.to_vec()).await?;
    }
    sync_stream(item).await
}

/// With `SaveLyricsWithMedia` in the track's library, the text goes beside the track on `media`; false when it did not.
async fn beside_track(item: &Item, ext: &str, body: &[u8]) -> laravel::Result<bool> {
    let Some(track) = item.path.as_deref() else { return Ok(false) };
    if !saves_with_media(item).await? {
        return Ok(false);
    }
    let Ok(disk) = storage::disk("media") else { return Ok(false) };
    Ok(disk.put(&Path::new(track).with_extension(ext).to_string_lossy(), body.to_vec()).await.is_ok())
}

/// Whether the item's library has `SaveLyricsWithMedia` on.
pub async fn saves_with_media(item: &Item) -> laravel::Result<bool> {
    let Some(library) = item.library_id else { return Ok(false) };
    Ok(Library::find(library).await?.is_some_and(|l| l.options.as_ref().is_some_and(|o| o["SaveLyricsWithMedia"].as_bool() == Some(true))))
}

/// The uploaded lyrics (`lyrics/<id>.lrc|txt` on `local`), else the sidecar of the track on `media`.
pub async fn text_of(item: &Item) -> laravel::Result<Option<String>> {
    let mut candidates: Vec<(&str, String)> = ["lrc", "txt"].iter().map(|ext| ("local", format!("lyrics/{}.{ext}", item.id.simple()))).collect();
    if let Some(track) = &item.path {
        candidates.extend(["lrc", "txt"].iter().map(|ext| ("media", Path::new(track).with_extension(ext).to_string_lossy().into_owned())));
    }
    for (name, path) in candidates {
        let disk = storage::disk(name)?;
        if disk.exists(&path).await? {
            return Ok(Some(String::from_utf8_lossy(&disk.get(&path).await?).into_owned()));
        }
    }
    Ok(None)
}

/// Lists a Lyric stream on the track while some lyrics text exists for it, as `HasLyrics` reads.
pub async fn sync_stream(item: Item) -> laravel::Result<()> {
    let has = text_of(&item).await?.is_some();
    let Some(mut item) = Item::query().with(Item::media).filter(Item::id.eq(item.id)).first().await? else { return Ok(()) };
    let mut media = item.media_data().cloned().unwrap_or_default();
    if has == media.streams.iter().any(|s| s.kind == "Lyric") {
        return Ok(());
    }
    media.streams.retain(|s| s.kind != "Lyric");
    if has {
        media.streams.push(larafin_scan::lyric_stream(media.streams.len()));
    }
    item.save_media(media).await
}
