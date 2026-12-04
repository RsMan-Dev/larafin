//! Scans the music libraries: `Artist/Album/NN - Title.ext` becomes a MusicArtist, its MusicAlbum and the Audio tracks.

use std::collections::HashSet;

use laravel::db;
use laravel::model::create;
use laravel::storage;
use laravel::str::Uuid;
use serde_json::Value;

use super::{Counts, below, digits, media_from_probe, probe, prune};
use crate::jellyfin::api::edit::sync_genres;
use crate::models::{Image, Item, Library, media_file};

const AUDIO_EXTENSIONS: [&str; 14] = ["mp3", "flac", "m4a", "aac", "ogg", "oga", "opus", "wav", "wma", "ape", "wv", "alac", "aiff", "dsf"];
const COVERS: [&str; 5] = ["cover.jpg", "folder.jpg", "front.jpg", "cover.png", "folder.png"];

/// Adds the tracks of a music library that have no item yet, then removes the tracks whose files are gone.
pub async fn scan_music(library: &Library, ffprobe: &str, found: &[(&str, String)], items: &mut Vec<Item>) -> laravel::Result<Counts> {
    let mut counts = Counts::default();
    let listed: HashSet<&str> = found.iter().map(|(_, f)| f.as_str()).collect();
    let known: HashSet<String> = items.iter().filter(|i| i.kind == "Audio").filter_map(|i| i.path.clone()).collect();
    let disk = storage::disk("media")?;
    for (root, file) in found.iter().filter(|(_, f)| is_audio(f) && !known.contains(f.as_str())) {
        let ext = file.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_lowercase());
        let info = probe(ffprobe, &media_file(file)?).await.unwrap_or(Value::Null);
        let (media, runtime) = media_from_probe(&info, &ext);
        let size = disk.size(file).await? as i64;
        let tags = tags(&info);
        let place = place(root, file);

        let album_artist = tags.album_artist.or(place.artist.map(str::to_owned)).unwrap_or_else(|| "Unknown Artist".to_owned());
        let artist = match items.iter().find(|i| i.kind == "MusicArtist" && i.name == album_artist).map(|i| i.id) {
            Some(id) => id,
            None => {
                let item = create!(Item { library_id: library.id, kind: "MusicArtist", name: album_artist.clone(), sort_name: Item::sort_key(&album_artist) }).await?;
                let id = item.id;
                items.push(item);
                id
            }
        };

        let album_name = tags.album.or(place.album.map(str::to_owned)).unwrap_or_else(|| "Unknown Album".to_owned());
        let album = match items.iter().find(|i| i.kind == "MusicAlbum" && i.parent_id == Some(artist) && i.name == album_name).map(|i| i.id) {
            Some(id) => id,
            None => {
                let cover = COVERS.iter().map(|c| format!("{}/{c}", place.album_path)).find(|p| listed.contains(p.as_str())).map(|path| Image { kind: "Primary".to_owned(), disk: "media".to_owned(), path, ..Default::default() });
                let item = create!(Item { library_id: library.id, kind: "MusicAlbum", parent_id: artist, name: album_name.clone(), sort_name: Item::sort_key(&album_name), year: tags.year, artists: Some(db::Json(vec![album_artist.clone()])), images: cover.map(|c| db::Json(vec![c])) }).await?;
                let id = item.id;
                items.push(item);
                id
            }
        };

        let title = tags.title.unwrap_or_else(|| place.title.to_owned());
        let artists = if tags.artists.is_empty() { vec![album_artist] } else { tags.artists };
        let track = create!(Item { library_id: library.id, kind: "Audio", parent_id: album, name: title.clone(), sort_name: Item::sort_key(&title), index_number: tags.track.or(place.track), parent_index_number: tags.disc.or(place.disc), year: tags.year, path: file.clone(), size: size, media: crate::models::Stored::from(media), runtime_seconds: runtime, artists: Some(db::Json(artists)) }).await?;
        sync_genres(&track, &tags.genres).await?;
        counts.added += 1;
    }

    // An unmounted share lists nothing: only roots that listed a file may lose tracks.
    let live: HashSet<&str> = found.iter().map(|(root, _)| *root).collect();
    let gone: Vec<Uuid> = items
        .iter()
        .filter(|i| i.kind == "Audio" && i.path.as_deref().is_some_and(|p| !listed.contains(p) && live.iter().any(|root| p.starts_with(&format!("{root}/")))))
        .map(|i| i.id)
        .collect();
    if !gone.is_empty() {
        counts.removed = Item::destroy(gone).await?;
        prune(library, "MusicAlbum").await?;
        prune(library, "MusicArtist").await?;
    }
    Ok(counts)
}

fn is_audio(file: &str) -> bool {
    file.rsplit_once('.').is_some_and(|(_, ext)| AUDIO_EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext)))
}

/// The tags of a track as ffprobe reads them (`format.tags`, keys in any case); names split on ";" and "/".
#[derive(Debug, Default, PartialEq)]
struct Tags {
    title: Option<String>,
    artists: Vec<String>,
    album_artist: Option<String>,
    album: Option<String>,
    track: Option<i32>,
    disc: Option<i32>,
    genres: Vec<String>,
    year: Option<i32>,
}

fn tags(probe: &Value) -> Tags {
    let tag = |key: &str| {
        probe["format"]["tags"].as_object()?.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).and_then(|(_, v)| v.as_str()).map(str::trim).filter(|v| !v.is_empty()).map(str::to_owned)
    };
    let names = |key: &str| tag(key).map(|v| split_names(&v)).unwrap_or_default();
    Tags {
        title: tag("title"),
        artists: names("artist"),
        album_artist: tag("album_artist"),
        album: tag("album"),
        track: tag("track").and_then(|t| digits(&t).map(|(n, _)| n)),
        disc: tag("disc").and_then(|d| digits(&d).map(|(n, _)| n)),
        genres: names("genre"),
        year: tag("date").and_then(|d| d.get(..4)?.parse().ok()),
    }
}

fn split_names(v: &str) -> Vec<String> {
    v.split([';', '/']).map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned).collect()
}

/// What a track's path says: its artist and album folders, its disc folder, and the track number and title in its name.
struct Place<'a> {
    artist: Option<&'a str>,
    album: Option<&'a str>,
    album_path: String,
    disc: Option<i32>,
    track: Option<i32>,
    title: &'a str,
}

fn place<'a>(root: &str, file: &'a str) -> Place<'a> {
    const SEP: [char; 4] = [' ', '-', '.', '_'];
    let mut dirs: Vec<&str> = below(root, file).split('/').collect();
    let name = dirs.pop().unwrap_or_default();
    let disc = dirs.last().and_then(|d| disc_number(d));
    if disc.is_some() {
        dirs.pop();
    }
    // Without an artist folder above the album, the album is "Album/…" and its artist is unknown.
    let album = dirs.last().copied();
    let artist = dirs.len().checked_sub(2).map(|i| dirs[i]);
    let album_path = format!("{root}/{}", dirs.join("/")).trim_end_matches('/').to_owned();
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let (track, title) = match digits(stem) {
        Some((n, rest)) if !rest.trim_matches(SEP).is_empty() => (Some(n), rest.trim_matches(SEP)),
        _ => (None, stem),
    };
    Place { artist, album, album_path, disc, track, title }
}

/// The disc number of a folder: "CD1", "Disc 2", "Disk 2".
fn disc_number(folder: &str) -> Option<i32> {
    let lower = folder.to_lowercase();
    let number = lower.strip_prefix("cd").or(lower.strip_prefix("disc")).or(lower.strip_prefix("disk"))?;
    number.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn tags_are_read_whatever_the_key_case() {
        let t = tags(&json!({ "format": { "tags": { "TRACK": "3/12", "Artist": "A; B", "DATE": "2001-03-12", "disc": "2", "GENRE": "Pop/Rock", "album": "Discovery" } } }));
        assert_eq!(t.track, Some(3));
        assert_eq!(t.disc, Some(2));
        assert_eq!(t.artists, ["A", "B"]);
        assert_eq!(t.genres, ["Pop", "Rock"]);
        assert_eq!(t.year, Some(2001));
        assert_eq!(t.album.as_deref(), Some("Discovery"));
        assert_eq!(tags(&Value::Null), Tags::default());
    }

    #[test]
    fn paths_give_artist_album_disc_and_track() {
        let p = place("music", "music/Daft Punk/Discovery/CD2/03 - Digital Love.mp3");
        assert_eq!((p.artist, p.album, p.album_path.as_str(), p.disc, p.track, p.title), (Some("Daft Punk"), Some("Discovery"), "music/Daft Punk/Discovery", Some(2), Some(3), "Digital Love"));
        let p = place("music", "music/Discovery/Aerodynamic.mp3");
        assert_eq!((p.artist, p.album, p.track, p.title), (None, Some("Discovery"), None, "Aerodynamic"));
    }
}
