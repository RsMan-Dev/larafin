//! Music videos and mixed libraries: a clip is a `MusicVideo` named by its file, its artists read from its NFO or its tags.

use std::collections::HashSet;

use laravel::db;
use laravel::model::update;
use serde_json::Value;

use super::music::tags;
use super::nfo::read_nfo;
use super::{is_video, probe};
use crate::models::{Item, Library, media_file};

/// The kind of a video of a library: a clip is a `MusicVideo`, a file at the root of a mixed library a `Video`, else a `Movie`.
pub(super) fn kind(library: &Library, at_root: bool) -> &'static str {
    kind_of(&library.kind, at_root)
}

fn kind_of(library: &str, at_root: bool) -> &'static str {
    match (library, at_root) {
        ("musicvideos", _) => "MusicVideo",
        ("mixed", true) => "Video",
        _ => "Movie",
    }
}

/// A clip is named by its file, or by its folder when the folder holds no other video; the name is not cleaned up.
pub(super) fn name(library: &Library, root: &str, dir: &str, base: &str, listed: &HashSet<&str>) -> Option<String> {
    if library.kind != "musicvideos" {
        return None;
    }
    let videos = listed.iter().filter(|f| is_video(f) && f.rsplit_once('/').map_or("", |(d, _)| d) == dir).count();
    let folder = dir.rsplit('/').next().filter(|_| dir != root && videos == 1);
    Some(folder.unwrap_or(base).to_owned())
}

/// Writes a clip's artists and album: the NFO's `<artist>` and `<album>` first, else its tags, as a track's are read.
/// Other kinds come back as they are.
pub(super) async fn enrich(mut item: Item, ffprobe: &str, options: &Value, nfo_path: &str) -> laravel::Result<Item> {
    if item.kind != "MusicVideo" {
        return Ok(item);
    }
    let path = item.path.clone().unwrap_or_default();
    let info = probe(ffprobe, &media_file(&path)?, false).await.unwrap_or(Value::Null);
    let tags = tags(&info, options);
    let nfo = read_nfo(&media_file(nfo_path)?).unwrap_or_default();
    let artists = if nfo.artists.is_empty() { tags.artists } else { nfo.artists };
    let year = item.year.or(tags.year);
    let album = nfo.album.or(tags.album);
    update!(item { artists: (!artists.is_empty()).then(|| db::Json(artists)), year: year, album: album }).await?;
    Ok(item)
}

#[cfg(test)]
mod tests {
    use super::kind_of;

    #[test]
    fn kind_follows_library_and_place() {
        assert_eq!(kind_of("musicvideos", false), "MusicVideo");
        assert_eq!(kind_of("musicvideos", true), "MusicVideo");
        assert_eq!(kind_of("mixed", true), "Video");
        assert_eq!(kind_of("mixed", false), "Movie");
        assert_eq!(kind_of("movies", true), "Movie");
    }
}
