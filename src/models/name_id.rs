//! The ids Jellyfin gives persons, genres and studios: a .NET GUID of the MD5 of their type and of their folder under
//! `metadata`, so a link or favorite kept from Jellyfin finds the same name here.

use laravel::str::Uuid;
use md5::{Digest, Md5};

/// Jellyfin's `GetItemByNameFolderName` budget, in UTF-8 bytes.
const MAX_FOLDER_BYTES: usize = 128;

/// `kind` is `Person`, `Genre`, `MusicGenre`, `Studio`, `Year` or `MusicArtist` (one without an item here).
// shortcut: assumes Jellyfin's default layout (metadata under the program data folder), the only one seen; a server
// with a custom metadata path hashed absolute paths, and its ids would need importing instead.
pub fn name_id(kind: &str, name: &str) -> Uuid {
    let (kind, dir) = match kind {
        "Person" => ("MediaBrowser.Controller.Entities.Person", "People"),
        "MusicGenre" => ("MediaBrowser.Controller.Entities.Audio.MusicGenre", "MusicGenre"),
        "Studio" => ("MediaBrowser.Controller.Entities.Studio", "Studio"),
        "Year" => ("MediaBrowser.Controller.Entities.Year", "Year"),
        "MusicArtist" => ("MediaBrowser.Controller.Entities.Audio.MusicArtist", "artists"),
        _ => ("MediaBrowser.Controller.Entities.Genre", "Genre"),
    };
    let folder = folder(name);
    // A person's folder sits under its first letter or digit.
    let letter = (dir == "People").then(|| folder.chars().find(|c| c.is_alphanumeric())).flatten().map(|c| format!("{c}\\")).unwrap_or_default();
    guid(&format!("{kind}{}", format!("metadata\\{dir}\\{letter}{folder}").to_lowercase()))
}

/// Jellyfin's id of a library's physical folder, `GetNewItemId(path, typeof(Folder))`, from the path as stored here.
pub fn folder_id(path: &str) -> Uuid {
    guid(&format!("MediaBrowser.Controller.Entities.Folder{}", path.trim_end_matches('/').to_lowercase()))
}

/// Jellyfin's id of an item read from a file or folder, `GetNewItemId(path, type)` with case-sensitive ids (its
/// default), so a Jellyfin scanning the same files finds the same ids; `None` for a kind it names otherwise.
pub fn item_id(kind: &str, path: &str) -> Option<Uuid> {
    let class = match kind {
        "Movie" => "Movies.Movie",
        "Series" | "Season" | "Episode" => &format!("TV.{kind}"),
        "Audio" | "MusicAlbum" | "MusicArtist" => &format!("Audio.{kind}"),
        "Video" | "MusicVideo" | "Trailer" | "Book" | "AudioBook" | "Photo" | "PhotoAlbum" => kind,
        _ => return None,
    };
    Some(guid(&format!("MediaBrowser.Controller.Entities.{class}{}", jellyfin_path(path))))
}

/// The path Jellyfin sees for a path of the `media` disk.
pub fn jellyfin_path(path: &str) -> String {
    format!("{}/{}", media_root(), path.trim_start_matches('/'))
}

/// `JELLYFIN_MEDIA_ROOT` without its trailing slash.
pub fn media_root() -> String {
    laravel::config().section::<crate::config::services::Jellyfin>().media_root.trim_end_matches('/').to_owned()
}

/// Jellyfin's `Etag`: its `GetMD5` of the item's last save, here its update time as text.
pub fn etag(saved: &str) -> String {
    guid(saved).simple().to_string()
}

/// `new Guid(MD5(UTF-16LE(text)))`.
pub(crate) fn guid(text: &str) -> Uuid {
    let bytes: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    Uuid::from_bytes_le(Md5::digest(&bytes).into())
}

/// Path characters become spaces, then trimmed with any trailing dots; a long name keeps a prefix and a hash of itself.
pub fn folder(name: &str) -> String {
    let valid: String = name.chars().map(|c| if c < ' ' || "\"<>|:*?\\/".contains(c) { ' ' } else { c }).collect();
    let valid = valid.trim().trim_end_matches('.');
    if valid.len() <= MAX_FOLDER_BYTES {
        return valid.to_owned();
    }
    let suffix = format!("-{}", guid(valid).simple());
    let budget = MAX_FOLDER_BYTES - suffix.len();
    let end = valid.char_indices().map(|(i, c)| i + c.len_utf8()).take_while(|&end| end <= budget).last().unwrap_or(0);
    format!("{}{suffix}", &valid[..end])
}

#[cfg(test)]
mod tests {
    use super::{channel_id, guid, name_id};

    /// Ids read from a Jellyfin 12.4 database, for files under `/media`.
    #[test]
    fn matches_the_ids_jellyfin_gives_files() {
        let movie = "MediaBrowser.Controller.Entities.Movies.Movie/media/movies/Alpha Test (2001)/Alpha Test (2001).mp4";
        assert_eq!(guid(movie).simple().to_string(), "4d6273f78edac97feec3c827a790faee");
        let book = "MediaBrowser.Controller.Entities.AudioBook/media/books/Le Livre Audio/livre.m4b";
        assert_eq!(guid(book).simple().to_string(), "240f11218587e8492c07479c25e44d71");
    }

    #[test]
    fn matches_the_ids_jellyfin_computes() {
        let cases = [
            ("Genre", "Science Fiction", "0430d514c35e1f158fa93f1eeb8361ea"),
            ("Studio", "A24", "caf96e5a85f46bfb8e9ba0d1dac05033"),
            ("Person", "Amélie Poulain", "bc79fb2267b4eb4a13a66cb4f0323f95"),
            ("Person", "\"Weird\" Al: Yankovic.", "ff1f76bbf853146341f93b881d67f2e3"),
            ("Person", "-- 50 Cent", "118d6c0227d791723ced853b1a08d393"),
            ("Person", "***", "7edda47ff358130711cc8638a070ebaa"),
            ("Studio", &"X".repeat(140), "1ec4d14e79ce313fb2f6087c3406cc62"),
            ("MusicGenre", "Hip-Hop", "d2615dd98d4328aecc95c00d202375df"),
            ("Year", "1966", "9551a1204491d5848aa243552e6cbeab"),
        ];
        for (kind, name, id) in cases {
            assert_eq!(name_id(kind, name).simple().to_string(), id, "{kind} {name}");
        }
    }

    /// Values computed outside this code, from Jellyfin's algorithm (MD5 of UTF-16LE as a GUID, then the lowercased key).
    #[test]
    fn a_channel_has_the_id_jellyfin_gives_it() {
        let m3u = channel_id("m3u", "https://tuner.test/lineup.m3u", "https://tuner.test/stream/1", None);
        assert_eq!(m3u.unwrap().simple().to_string().to_uppercase(), "0054BCE78285F01308B1A47F1A0126A7");
        let hdhr = channel_id("hdhomerun", "http://192.168.1.9", "http://192.168.1.9:5004/auto/v5.1", Some("5.1"));
        assert_eq!(hdhr.unwrap().simple().to_string().to_uppercase(), "C5EEC3A0F756DC266F8CCB4155D5177A");
        assert!(channel_id("other", "", "", None).is_none());
    }
}

/// Jellyfin's id of a live TV channel, `GetInternalChannelId("Emby", external)`: the external id is the tuner's own,
/// `m3u_` + the GUIDs of the playlist and the stream for M3U (M3uParser.cs:104), `hdhr_` + the guide number for HDHomeRun.
pub fn channel_id(kind: &str, tuner_url: &str, stream_url: &str, number: Option<&str>) -> Option<Uuid> {
    let external = match kind {
        "m3u" => format!("m3u_{}{}", guid(tuner_url).simple(), guid(stream_url).simple()),
        "hdhomerun" => format!("hdhr_{}", number?),
        _ => return None,
    };
    Some(guid(&format!("MediaBrowser.Controller.LiveTv.LiveTvChannel{}", format!("emby{external}4").to_lowercase())))
}
