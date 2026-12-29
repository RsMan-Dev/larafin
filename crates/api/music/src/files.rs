use std::path::Path;

use larafin_db::Item;
use larafin_lyrics::saves_with_media;
use laravel::storage;

/// Removes the lyrics `beside_track` wrote, when the track's library saves them with media.
pub(crate) async fn remove_beside_track(item: &Item) -> laravel::Result<()> {
    let Some(track) = item.path.as_deref() else { return Ok(()) };
    if !saves_with_media(item).await? {
        return Ok(());
    }
    let disk = storage::disk("media")?;
    for ext in ["lrc", "txt"] {
        let path = Path::new(track).with_extension(ext).to_string_lossy().into_owned();
        if disk.exists(&path).await? {
            disk.delete(&path).await?;
        }
    }
    Ok(())
}

pub(crate) async fn clear(item: &Item) -> laravel::Result<()> {
    let disk = storage::disk("local")?;
    for ext in ["lrc", "txt"] {
        let path = format!("lyrics/{}.{ext}", item.id.simple());
        if disk.exists(&path).await? {
            disk.delete(&path).await?;
        }
    }
    Ok(())
}
