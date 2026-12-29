//! Scans the music libraries: `Artist/Album/NN - Title.ext` becomes a MusicArtist, its MusicAlbum and the Audio tracks.

use std::collections::{BTreeMap, HashSet};

use laravel::model::{create, update};
use laravel::storage;
use laravel::str::Uuid;
use serde_json::Value;

use crate::embedded::flag;
use crate::probe::{Probe, media_from_probe, probe};
use crate::scan::{Counts, below, digits, prune};
use larafin_db::{Image, Item, LazyJson, Library, MediaStream, media_file};
use larafin_metadata::sync_genres;

pub(crate) const AUDIO_EXTENSIONS: [&str; 16] = ["mp3", "flac", "m4a", "m4b", "mka", "aac", "ogg", "oga", "opus", "wav", "wma", "ape", "wv", "alac", "aiff", "dsf"];

pub(crate) const COVERS: [&str; 5] = ["cover.jpg", "folder.jpg", "front.jpg", "cover.png", "folder.png"];

/// Adds the tracks of a music library that have no item yet, then removes the tracks whose files are gone.
pub(crate) async fn scan_music(library: &Library, ffprobe: &str, found: &[(&str, String)], items: &mut Vec<Item>) -> laravel::Result<Counts> {
    let rules = larafin_db::current_sort_rules().await?;
    let mut counts = Counts::default();
    let mut touched = HashSet::new();
    let listed: HashSet<&str> = found.iter().map(|(_, f)| f.as_str()).collect();
    let known: HashSet<String> = items.iter().filter(|i| i.kind == "Audio").filter_map(|i| i.path.clone()).collect();
    let disk = storage::disk("media")?;
    let options = library.options.clone().unwrap_or_default();
    // As Jellyfin's `CoreResolutionIgnoreRule`, a `theme` audio file is a theme song, never a track.
    for (root, file) in found.iter().filter(|(_, f)| is_audio(f) && crate::scan::stem_of(f) != "theme" && !known.contains(f.as_str())) {
        let ext = file.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_lowercase());
        let info = probe(ffprobe, &media_file(file)?, false).await.unwrap_or_default();
        let (mut media, runtime) = media_from_probe(&info, &ext);
        if ["lrc", "txt"].iter().any(|e| listed.contains(std::path::Path::new(file).with_extension(e).to_string_lossy().as_ref())) {
            media.streams.push(lyric_stream(media.streams.len()));
        }
        let size = disk.size(file).await? as i64;
        let tags = tags(&info, &options);
        let place = place(root, file);

        let album_artist = album_artist_of(tags.album_artist.as_deref(), place.artist, &tags.artists);
        let artist = match items.iter().find(|i| i.kind == "MusicArtist" && i.name == album_artist).map(|i| i.id) {
            Some(id) => id,
            None => {
                let ids = tags.ids(&[("MusicBrainzArtist", &tags.artist_mbid)]);
                let item = create!(Item { library_id: library.id, kind: "MusicArtist", name: album_artist.clone(), sort_name: rules.key(&album_artist), provider_ids: ids }).await?;
                let id = item.id;
                items.push(item);
                id
            }
        };

        let album_name = tags.album.clone().or(place.album.map(str::to_owned)).unwrap_or_else(|| "Unknown Album".to_owned());
        let album = match items.iter_mut().find(|i| i.kind == "MusicAlbum" && i.parent_id == Some(artist) && i.name == album_name) {
            // Jellyfin keeps the first album gain a track gives.
            Some(album) if album.normalization_gain.is_none() && tags.album_gain.is_some() => {
                update!(album { normalization_gain: tags.album_gain }).await?;
                album.id
            }
            Some(album) => album.id,
            None => {
                let cover = match COVERS.iter().map(|c| format!("{}/{c}", place.album_path)).find(|p| listed.contains(p.as_str())) {
                    Some(path) => {
                        let (width, height) = dimensions(&path).await.unzip();
                        let mut image = Image { kind: "Primary".to_owned(), disk: "media".to_owned(), path, width, height, ..Default::default() };
                        image.stamp();
                        Some(image)
                    }
                    None => None,
                };
                let item = create!(Item { library_id: library.id, kind: "MusicAlbum", parent_id: artist, name: album_name.clone(), sort_name: rules.key(&album_name), year: tags.year, artists: Some(LazyJson::from(vec![album_artist.clone()])), album_artist_list: Some(LazyJson::from(vec![album_artist.clone()])), images: cover.map(|c| LazyJson::from(vec![c])), normalization_gain: tags.album_gain, provider_ids: tags.ids(&[("MusicBrainzAlbum", &tags.album_mbid), ("MusicBrainzReleaseGroup", &tags.release_group_mbid)]) }).await?;
                let id = item.id;
                items.push(item);
                id
            }
        };

        let title = tags.title.clone().unwrap_or_else(|| place.title.to_owned());
        let artists = if tags.artists.is_empty() { vec![album_artist] } else { tags.artists.clone() };
        for name in &artists {
            if !items.iter().any(|i| i.kind == "MusicArtist" && &i.name == name) {
                let item = create!(Item { library_id: library.id, kind: "MusicArtist", name: name.clone(), sort_name: rules.key(name) }).await?;
                items.push(item);
            }
        }
        let created = crate::scan::modified_at(file).await;
        let mut track = create!(Item { created_at: created, library_id: library.id, kind: "Audio", parent_id: album, name: title.clone(), sort_name: rules.key_of("Audio", &title, tags.disc.or(place.disc), tags.track.or(place.track)), index_number: tags.track.or(place.track), parent_index_number: tags.disc.or(place.disc), year: tags.year, path: file.clone(), size: size, runtime_seconds: runtime, artists: Some(LazyJson::from(artists)), normalization_gain: tags.track_gain }).await?;
        track.save_media(media).await?;
        sync_genres(&track, &tags.genres).await?;
        touched.insert(album);
        counts.added += 1;
        counts.added_ids.push(track.id);
    }

    // A cover stored before its size could be read gets the size on a later scan.
    for album in items.iter_mut().filter(|i| i.kind == "MusicAlbum") {
        let Some(mut images) = album.images.as_deref().cloned() else { continue };
        let Some(cover) = images.iter_mut().find(|i| i.kind == "Primary" && i.width.is_none()) else { continue };
        let Some((width, height)) = dimensions(&cover.path).await else { continue };
        cover.width = Some(width);
        cover.height = Some(height);
        update!(album { images: Some(LazyJson::from(images)) }).await?;
    }

    // An unmounted share lists nothing: only roots that listed a file may lose tracks.
    let live: HashSet<&str> = found.iter().map(|(root, _)| *root).collect();
    let gone: Vec<&Item> = items
        .iter()
        .filter(|i| i.kind == "Audio" && i.path.as_deref().is_some_and(|p| !listed.contains(p) && live.iter().any(|root| p.starts_with(&format!("{root}/")))))
        .collect();
    if !gone.is_empty() {
        // An album that loses tracks has its artists, runtime and genres recomputed below.
        touched.extend(gone.iter().filter_map(|t| t.parent_id));
        counts.removed_ids = gone.iter().map(|t| t.id).collect();
        counts.removed = crate::scan::destroy(gone).await?;
        prune(library, "MusicAlbum", &HashSet::new()).await?;
    }

    // An album's artists, runtime and genres come from its tracks, so they are recomputed once the loop has added or removed them.
    for id in touched {
        let mut tracks = Item::query().with(Item::genres).filter(Item::kind.eq("Audio") & Item::parent_id.eq(id)).get().await?;
        if tracks.is_empty() {
            continue; // pruned with its last track
        }
        tracks.sort_by(|a, b| (a.index_number, &a.name).cmp(&(b.index_number, &b.name)));
        let mut artists: Vec<String> = Vec::new();
        for name in tracks.iter().flat_map(|t| t.artists.iter().flat_map(|a| a.value().iter())) {
            if !artists.contains(name) {
                artists.push(name.clone());
            }
        }
        let genres: Vec<String> = tracks.iter().flat_map(|t| t.genres.try_loaded().into_iter().flatten().map(|g| g.name.clone())).collect();
        let runtimes: Vec<i32> = tracks.iter().filter_map(|t| t.runtime_seconds).collect();
        let runtime = (!runtimes.is_empty()).then(|| runtimes.iter().sum::<i32>());
        let Some(album) = items.iter_mut().find(|i| i.id == id) else { continue };
        update!(album { artists: Some(LazyJson::from(artists)), runtime_seconds: runtime }).await?;
        sync_genres(album, &genres).await?;
    }
    if counts.removed > 0 {
        // A guest artist has no album of its own: it stays while a track or an album names it.
        let left = Item::query().filter(Item::library_id.eq(library.id) & Item::kind.is_in(["Audio", "MusicAlbum"])).get().await?;
        let cited: HashSet<&String> = left.iter().flat_map(|i| i.artists.iter().chain(&i.album_artist_list).flat_map(|a| a.value().iter())).collect();
        let kept: HashSet<Uuid> = items.iter().filter(|i| i.kind == "MusicArtist" && cited.contains(&i.name)).map(|i| i.id).collect();
        prune(library, "MusicArtist", &kept).await?;
    }

    Ok(counts)
}

/// The artist of an album, as Jellyfin picks it: the album-artist tag, then the artist folder, then the first track artist.
pub(crate) fn album_artist_of(tag: Option<&str>, folder: Option<&str>, artists: &[String]) -> String {
    tag.or(folder).or(artists.first().map(String::as_str)).unwrap_or("Unknown Artist").to_owned()
}

/// The size of a picture on the media disk, read off the async threads; None when it cannot be read.
pub(crate) async fn dimensions(path: &str) -> Option<(i64, i64)> {
    let file = media_file(path).ok()?;
    let (width, height) = tokio::task::spawn_blocking(move || image::image_dimensions(file).ok()).await.ok().flatten()?;
    Some((i64::from(width), i64::from(height)))
}

pub(crate) fn is_audio(file: &str) -> bool {
    file.rsplit_once('.').is_some_and(|(_, ext)| AUDIO_EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext)))
}

/// The tags of a track as ffprobe reads them (`format.tags`, keys in any case); names split on ";" and "/".
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Tags {
    title: Option<String>,
    pub(crate) artists: Vec<String>,
    album_artist: Option<String>,
    pub(crate) album: Option<String>,
    track: Option<i32>,
    disc: Option<i32>,
    genres: Vec<String>,
    pub(crate) year: Option<i32>,
    track_gain: Option<f64>,
    album_gain: Option<f64>,
    artist_mbid: Option<String>,
    album_mbid: Option<String>,
    release_group_mbid: Option<String>,
}

impl Tags {
    /// The MusicBrainz ids found, as provider ids; `None` without any.
    fn ids(&self, keys: &[(&str, &Option<String>)]) -> Option<LazyJson<BTreeMap<String, String>>> {
        let ids: BTreeMap<String, String> = keys.iter().filter_map(|(k, v)| Some((k.to_string(), (*v).clone()?))).collect();
        (!ids.is_empty()).then_some(LazyJson::from(ids))
    }
}

/// The stream Jellyfin lists for a track's lyrics file, after its audio streams.
pub fn lyric_stream(index: usize) -> MediaStream {
    MediaStream { index: Some(index as i64), kind: "Lyric".to_owned(), ..Default::default() }
}

pub(crate) fn tags(probe: &Probe, options: &Value) -> Tags {
    let tag = |key: &str| probe.format.tag(key);
    // Without `UseCustomTagDelimiters` a tag splits on ';' alone, the joiner ffprobe gives repeated tags.
    let list = |key: &str, default: &[&str]| options[key].as_array().map_or_else(|| default.iter().map(|d| d.to_string()).collect(), |l| l.iter().filter_map(Value::as_str).map(str::to_owned).collect());
    let delimiters: Vec<String> = if flag(options, "UseCustomTagDelimiters", false) { list("CustomTagDelimiters", &["/", "|", ";", "\\"]) } else { vec![";".to_owned()] };
    let whitelist = list("DelimiterWhitelist", &[]);
    let split = |v: Option<String>| v.map(|v| split_names(&v, &delimiters, &whitelist)).unwrap_or_default();
    let (artist, album_artist) = if flag(options, "PreferNonstandardArtistsTag", false) {
        (tag("ARTISTS").or(tag("artist")), tag("ALBUMARTISTS").or(tag("album_artist")))
    } else {
        (tag("artist"), tag("album_artist"))
    };
    Tags {
        title: tag("title"),
        artists: split(artist),
        album_artist: split(album_artist).into_iter().next(),
        album: tag("album"),
        track: tag("track").and_then(|t| digits(&t).map(|(n, _)| n)),
        disc: tag("disc").and_then(|d| digits(&d).map(|(n, _)| n)),
        genres: split(tag("genre")),
        year: tag("date").and_then(|d| d.get(..4)?.parse().ok()),
        track_gain: tag("replaygain_track_gain").and_then(|g| gain(&g)),
        album_gain: tag("replaygain_album_gain").and_then(|g| gain(&g)),
        // Vorbis comments name them MUSICBRAINZ_*, ID3 frames "MusicBrainz * Id"; the first of a list.
        artist_mbid: tag("musicbrainz_albumartistid").or(tag("MusicBrainz Album Artist Id")).or(tag("musicbrainz_artistid")).or(tag("MusicBrainz Artist Id")).and_then(|v| split_names(&v, &[";".into(), "/".into()], &[]).into_iter().next()),
        album_mbid: tag("musicbrainz_albumid").or(tag("MusicBrainz Album Id")),
        release_group_mbid: tag("musicbrainz_releasegroupid").or(tag("MusicBrainz Release Group Id")),
    }
}

/// A ReplayGain tag such as "-6.48 dB" in dB, as Jellyfin's `AudioFileProber` reads it.
pub(crate) fn gain(tag: &str) -> Option<f64> {
    let number = if tag.to_lowercase().ends_with("db") { tag[..tag.len() - 2].trim() } else { tag };
    number.parse::<f32>().ok().filter(|g| g.is_finite()).map(f64::from)
}

/// The names a tag lists: split on `delimiters`, but each whitelisted name (matched without case) stays whole. Trimmed,
/// without empty or repeated names.
pub(crate) fn split_names(v: &str, delimiters: &[String], whitelist: &[String]) -> Vec<String> {
    let mut pieces = vec![(false, v.to_owned())];
    for kept in whitelist.iter().filter(|k| !k.is_empty()) {
        let key = kept.to_ascii_lowercase();
        pieces = pieces
            .into_iter()
            .flat_map(|(whole, text)| {
                if whole {
                    return vec![(true, text)];
                }
                let lower = text.to_ascii_lowercase();
                let (mut out, mut from) = (Vec::new(), 0);
                while let Some(at) = lower[from..].find(&key).map(|i| from + i) {
                    out.push((false, text[from..at].to_owned()));
                    out.push((true, text[at..at + key.len()].to_owned()));
                    from = at + key.len();
                }
                out.push((false, text[from..].to_owned()));
                out
            })
            .collect();
    }
    let mut names: Vec<String> = Vec::new();
    for (whole, text) in pieces {
        let parts = if whole { vec![text] } else { delimiters.iter().fold(vec![text], |parts, d| parts.iter().flat_map(|p| p.split(d.as_str())).map(str::to_owned).collect()) };
        for name in parts.iter().map(|p| p.trim()).filter(|p| !p.is_empty()) {
            if !names.iter().any(|n| n == name) {
                names.push(name.to_owned());
            }
        }
    }
    names
}

/// What a track's path says: its artist and album folders, its disc folder, and the track number and title in its name.
pub(crate) struct Place<'a> {
    artist: Option<&'a str>,
    album: Option<&'a str>,
    album_path: String,
    disc: Option<i32>,
    track: Option<i32>,
    title: &'a str,
}

pub(crate) fn place<'a>(root: &str, file: &'a str) -> Place<'a> {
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
pub(crate) fn disc_number(folder: &str) -> Option<i32> {
    let lower = folder.to_lowercase();
    let number = lower.strip_prefix("cd").or(lower.strip_prefix("disc")).or(lower.strip_prefix("disk"))?;
    number.trim().parse().ok()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn parsed(v: Value) -> Probe {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn tags_are_read_whatever_the_key_case() {
        let t = tags(&parsed(json!({ "format": { "tags": { "TRACK": "3/12", "Artist": "A; B", "DATE": "2001-03-12", "disc": "2", "GENRE": "Pop/Rock", "album": "Discovery" } } })), &Value::Null);
        assert_eq!(t.track, Some(3));
        assert_eq!(t.disc, Some(2));
        assert_eq!(t.artists, ["A", "B"]);
        assert_eq!(t.genres, ["Pop/Rock"]);
        assert_eq!(t.year, Some(2001));
        assert_eq!(t.album.as_deref(), Some("Discovery"));
        assert_eq!(tags(&Probe::default(), &Value::Null), Tags::default());
        let t = tags(&parsed(json!({ "format": { "tags": { "REPLAYGAIN_TRACK_GAIN": "-6.48 dB", "replaygain_album_gain": "+1.5", "MusicBrainz Album Artist Id": "a1/a2", "MUSICBRAINZ_RELEASEGROUPID": "rg" } } })), &Value::Null);
        assert_eq!((t.track_gain, t.album_gain), (Some(-6.48f32 as f64), Some(1.5)));
        assert_eq!((t.artist_mbid.as_deref(), t.release_group_mbid.as_deref(), t.album_mbid), (Some("a1"), Some("rg"), None));
        assert_eq!(gain("loud"), None);
    }

    #[test]
    fn paths_give_artist_album_disc_and_track() {
        let p = place("music", "music/Daft Punk/Discovery/CD2/03 - Digital Love.mp3");
        assert_eq!((p.artist, p.album, p.album_path.as_str(), p.disc, p.track, p.title), (Some("Daft Punk"), Some("Discovery"), "music/Daft Punk/Discovery", Some(2), Some(3), "Digital Love"));
        let p = place("music", "music/Discovery/Aerodynamic.mp3");
        assert_eq!((p.artist, p.album, p.track, p.title), (None, Some("Discovery"), None, "Aerodynamic"));
    }

    #[test]
    fn album_artist_comes_from_tag_then_folder_then_track_artist() {
        let artists = ["Artiste Paroles".to_owned(), "B".to_owned()];
        assert_eq!(album_artist_of(Some("Tag"), Some("Dossier"), &artists), "Tag");
        assert_eq!(album_artist_of(None, Some("Dossier"), &artists), "Dossier");
        assert_eq!(album_artist_of(None, None, &artists), "Artiste Paroles");
        assert_eq!(album_artist_of(None, None, &[]), "Unknown Artist");
    }

    #[test]
    fn tags_split_on_semicolon_only_unless_custom_delimiters() {
        let names = |v: &str, d: &[&str], w: &[&str]| split_names(v, &d.iter().map(|s| s.to_string()).collect::<Vec<_>>(), &w.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(names("AC/DC", &[";"], &[]), ["AC/DC"]);
        assert_eq!(names("A; B; A", &[";"], &[]), ["A", "B"]);
        assert_eq!(names("A/B | C", &["/", "|", ";", "\\"], &[]), ["A", "B", "C"]);
        assert_eq!(names("AC/DC; Queen", &[";"], &["ac/dc"]), ["AC/DC", "Queen"]);
        let custom = json!({ "UseCustomTagDelimiters": true, "CustomTagDelimiters": ["/", ";"], "DelimiterWhitelist": ["AC/DC"] });
        let t = tags(&parsed(json!({ "format": { "tags": { "artist": "AC/DC; Queen/Muse", "genre": "Rock/Pop" } } })), &custom);
        assert_eq!(t.artists, ["AC/DC", "Queen", "Muse"]);
        assert_eq!(t.genres, ["Rock", "Pop"]);
    }

    #[test]
    fn artist_tags_follow_the_nonstandard_preference() {
        let probe = parsed(json!({ "format": { "tags": { "artist": "Plain", "ARTISTS": "Listed", "album_artist": "Plain AA", "ALBUMARTISTS": "Listed AA" } } }));
        let t = tags(&probe, &Value::Null);
        assert_eq!((t.artists, t.album_artist.as_deref()), (vec!["Plain".to_owned()], Some("Plain AA")));
        let t = tags(&probe, &json!({ "PreferNonstandardArtistsTag": true }));
        assert_eq!((t.artists, t.album_artist.as_deref()), (vec!["Listed".to_owned()], Some("Listed AA")));
    }
}
