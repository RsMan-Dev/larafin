//! The external ids Jellyfin offers per kind of item, in its order, and the ones the extensions add.

use std::borrow::Cow;

use serde::Serialize;

/// One external id a client may look up: its provider name, key and the item type it applies to.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ExternalIdInfo {
    name: Cow<'static, str>,
    key: Cow<'static, str>,
    #[serde(rename = "Type", skip_serializing_if = "Option::is_none")]
    kind: Option<&'static str>,
}

/// The external ids Jellyfin offers per kind of item, in its order; a kind without any gets none.
pub fn infos(kind: &str) -> Vec<ExternalIdInfo> {
    let list: &[(&str, &str, Option<&str>)] = match kind {
        "Movie" => &[("IMDb", "Imdb", None), ("TheMovieDb", "Tmdb", Some("Movie")), ("TheMovieDb", "TmdbCollection", Some("BoxSet"))],
        "Trailer" => &[("IMDb", "Imdb", None), ("TheMovieDb", "TmdbCollection", Some("BoxSet"))],
        "MusicVideo" => &[("IMDb", "Imdb", None), ("IMVDb", "IMVDb", None), ("TheMovieDb", "TmdbCollection", Some("BoxSet"))],
        "Series" => &[("IMDb", "Imdb", None), ("TheMovieDb", "Tmdb", Some("Series")), ("Zap2It", "Zap2It", None)],
        "Season" => &[("TheMovieDb", "Tmdb", Some("Season"))],
        "Episode" => &[("IMDb", "Imdb", None), ("TheMovieDb", "Tmdb", Some("Episode"))],
        "Person" => &[("Comic Vine", "ComicVine", Some("Person")), ("IMDb", "Imdb", Some("Person")), ("TheMovieDb", "Tmdb", Some("Person"))],
        "MusicArtist" => &[("MusicBrainz", "MusicBrainzArtist", Some("Artist")), ("TheAudioDB", "AudioDbArtist", Some("Artist"))],
        "MusicAlbum" => &[
            ("MusicBrainz", "MusicBrainzAlbum", Some("Album")),
            ("MusicBrainz", "MusicBrainzArtist", Some("OtherArtist")),
            ("MusicBrainz", "MusicBrainzReleaseGroup", Some("ReleaseGroup")),
            ("TheAudioDB", "AudioDbAlbum", None),
            ("TheAudioDB", "AudioDbArtist", Some("OtherArtist")),
        ],
        "Audio" => &[
            ("MusicBrainz", "MusicBrainzAlbumArtist", Some("AlbumArtist")),
            ("MusicBrainz", "MusicBrainzAlbum", Some("Album")),
            ("MusicBrainz", "MusicBrainzArtist", Some("OtherArtist")),
            ("MusicBrainz", "MusicBrainzRecording", Some("Recording")),
            ("MusicBrainz", "MusicBrainzReleaseGroup", Some("ReleaseGroup")),
            ("MusicBrainz", "MusicBrainzTrack", Some("Track")),
            ("TheAudioDB", "AudioDbAlbum", Some("Album")),
            ("TheAudioDB", "AudioDbArtist", Some("OtherArtist")),
        ],
        "Book" => &[("Comic Vine", "ComicVine", None), ("Google Books", "GoogleBooks", None), ("ISBN", "ISBN", None)],
        _ => &[],
    };
    let mut infos: Vec<ExternalIdInfo> = list.iter().map(|&(name, key, applies)| ExternalIdInfo { name: name.into(), key: key.into(), kind: applies }).collect();
    let declared = larafin_extensions::external_ids().into_iter().filter(|s| s.types.is_empty() || s.types.iter().any(|t| t == kind));
    infos.extend(declared.map(|s| ExternalIdInfo { name: s.name.into(), key: s.key.into(), kind: None }));
    infos
}

