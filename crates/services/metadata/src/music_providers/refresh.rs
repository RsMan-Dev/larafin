//! Refreshes a music artist or album: its MusicBrainz id, then TheAudioDB's text and pictures.

use std::collections::BTreeMap;

use laravel::http::client;

use larafin_db::{Item, LazyJson, Library};
use larafin_images::store_bytes;

use super::audiodb::{ALBUM_PICTURES, ARTIST_PICTURES, AUDIODB};
use super::musicbrainz::{MUSICBRAINZ, musicbrainz_turn};
use super::first;
use crate::edit::{add_image, sync_genres};
use crate::providers::enabled;

/// Fills a music artist or album from MusicBrainz (its id, found by name) and TheAudioDB (text and images),
/// for the providers its library turns on. `replace` overwrites what the item already has.
pub async fn refresh(mut item: Item, language: &str, replace: bool, replace_images: bool) -> laravel::Result<()> {
    if item.lock_data {
        return Ok(());
    }
    let artist = match item.kind.as_str() {
        "MusicArtist" => true,
        "MusicAlbum" => false,
        _ => return Ok(()),
    };
    let library = match item.library_id {
        Some(id) => Library::find(id).await?,
        None => None,
    };
    let options = library.as_ref().and_then(|l| l.options.as_ref());
    let mut ids: BTreeMap<String, String> = item.provider_ids.as_deref().cloned().unwrap_or_default();
    let (mbid_key, search, query) = if artist {
        ("MusicBrainzArtist", "artist", format!("\"{}\"", item.name))
    } else {
        let by = item.artists.as_deref().and_then(|a| a.first()).map(|a| format!(" AND artist:\"{a}\"")).unwrap_or_default();
        ("MusicBrainzReleaseGroup", "release-group", format!("releasegroup:\"{}\"{by}", item.name))
    };
    if !ids.contains_key(mbid_key) && enabled(options, &item.kind, "MusicBrainz") {
        musicbrainz_turn().await?;
        let url = format!("{MUSICBRAINZ}/{search}/");
        if let Some(id) = first(&url, &[("query", &query), ("fmt", "json"), ("limit", "1")]).await?.and_then(|r| r.text("id").map(str::to_owned)) {
            ids.insert(mbid_key.to_owned(), id);
        }
    }
    let url = match (ids.get(mbid_key), ids.get("AudioDbArtist")) {
        (Some(mbid), _) if artist => format!("{AUDIODB}/artist-mb.php?i={mbid}"),
        (None, Some(id)) if artist => format!("{AUDIODB}/artist.php?i={id}"),
        (Some(mbid), _) => format!("{AUDIODB}/album-mb.php?i={mbid}"),
        _ => String::new(),
    };
    let found = match url.is_empty() || !enabled(options, &item.kind, "TheAudioDB") {
        true => None,
        false => first(&url, &[]).await?,
    };
    let Some(found) = found else {
        item.update().provider_ids(Some(LazyJson::from(ids))).await?;
        return Ok(());
    };
    let (prefix, year, images): (&str, &str, &[(&str, &str)]) = if artist { ("strBiography", "intFormedYear", ARTIST_PICTURES) } else { ("strDescription", "intYearReleased", ALBUM_PICTURES) };
    for (key, field) in [("AudioDbArtist", "idArtist"), ("AudioDbAlbum", "idAlbum"), ("MusicBrainzArtist", "strMusicBrainzID"), ("MusicBrainzAlbumArtist", "strMusicBrainzArtistID")] {
        // An album's strMusicBrainzID is its release group, already the key it was found by.
        if let Some(v) = found.text(field).filter(|_| artist || field != "strMusicBrainzID") {
            ids.insert(key.to_owned(), v.to_owned());
        }
    }
    let overview = found.localized(prefix, language).filter(|_| !item.locked("Overview") && (replace || item.overview.is_none())).or(item.overview.clone());
    let year = found.text(year).and_then(|y| y.parse().ok()).filter(|_| replace || item.year.is_none()).or(item.year);
    item.update().provider_ids(Some(LazyJson::from(ids))).overview(overview).year(year).await?;
    let genres: Vec<String> = ["strGenre", "strSubGenre"].iter().filter_map(|g| found.text(g)).map(str::to_owned).collect();
    if !genres.is_empty() && !item.locked("Genres") && (replace || item.genres().get().await?.is_empty()) {
        sync_genres(&item, &genres).await?;
    }
    let had: Vec<String> = item.images.as_deref().into_iter().flatten().map(|i| i.kind.clone()).collect();
    if replace_images && images.iter().any(|(k, f)| *k == "Backdrop" && found.text(f).is_some()) {
        let kept: Vec<_> = item.images.as_deref().into_iter().flatten().filter(|i| i.kind != "Backdrop").cloned().collect();
        item.update().images(Some(LazyJson::from(kept))).await?;
    }
    for (kind, field) in images {
        let Some(url) = found.text(field).filter(|_| replace_images || !had.iter().any(|h| h == kind)) else { continue };
        // A picture that cannot be fetched leaves the item as it was; the log says why.
        match download(url, kind, &item.id.simple().to_string()).await {
            Ok(entry) => add_image(&mut item, entry).await?,
            Err(e) => tracing::warn!(url, error = ?e, "TheAudioDB image skipped"),
        }
    }
    Ok(())
}

async fn download(url: &str, kind: &str, name: &str) -> laravel::Result<larafin_db::Image> {
    let response = client::get(url).await.map_err(|_| laravel::abort(502))?;
    if !response.successful() {
        return Err(laravel::abort(502));
    }
    store_bytes(response.bytes().to_vec(), kind, name).await
}

