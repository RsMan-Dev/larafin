pub(crate) const TMDB: &str = "TheMovieDb";

pub(crate) const OMDB: &str = "The Open Movie Database";

pub(crate) const KINDS: [&str; 9] = ["Movie", "Series", "Trailer", "BoxSet", "Person", "MusicAlbum", "MusicArtist", "MusicVideo", "Book"];

/// The Jellyfin name of a kind the search knows, whatever its case or underscores.
pub(crate) fn kind_name(kind: &str) -> Option<&'static str> {
    let kind = kind.replace('_', "");
    KINDS.into_iter().find(|k| k.eq_ignore_ascii_case(&kind))
}

/// The providers a kind searches, in Jellyfin's order.
pub(crate) fn providers(kind: &str) -> &'static [&'static str] {
    match kind {
        "Movie" | "Series" => &[TMDB, OMDB],
        "Trailer" => &[OMDB],
        "BoxSet" | "Person" => &[TMDB],
        "MusicArtist" => &["MusicBrainz", "TheAudioDB"],
        "MusicAlbum" => &["MusicBrainz"],
        _ => &[],
    }
}
