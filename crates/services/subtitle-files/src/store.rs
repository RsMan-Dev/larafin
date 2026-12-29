//! Subtitle files added by hand: stored beside the item's other tracks and listed as external streams.

use laravel::storage;

use larafin_db::{Item, MediaStream};

/// Stores a subtitle file beside the item's other added tracks and lists it as an external stream.
pub async fn keep(item: &mut Item, language: String, format: String, forced: bool, hearing_impaired: bool, bytes: Vec<u8>) -> laravel::Result<()> {
    let mut media = item.media_data().cloned().unwrap_or_default();
    let index = media.streams.iter().filter_map(|s| s.index).max().map_or(0, |i| i + 1);
    let path = format!("subtitles/uploaded/{}-{index}.{format}", item.id.simple());
    storage::disk("local")?.put(&path, bytes).await?;
    media.streams.push(MediaStream { index: Some(index), kind: "Subtitle".into(), codec: Some(format), language: Some(language),
        is_forced: forced, is_hearing_impaired: Some(hearing_impaired), is_external: true, uploaded: true, path: Some(path), ..Default::default() });
    item.save_media(media).await
}
