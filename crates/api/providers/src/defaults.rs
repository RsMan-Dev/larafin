use crate::kinds::GRABBER;

/// What a new library starts with (`IsMetadataFetcherEnabledByDefault`); an existing one has every provider on.
pub(crate) fn fetcher_on(name: &str, kind: &str, new: bool) -> bool {
    !new || match name {
        "TheMovieDb" => !matches!(kind, "Season" | "Episode" | "MusicVideo"),
        _ => matches!(name, "TheTVDB" | "TheAudioDB" | "MusicBrainz"),
    }
}

/// `IsImageFetcherEnabledByDefault`.
pub(crate) fn image_fetcher_on(name: &str, kind: &str, new: bool) -> bool {
    !new || match name {
        "TheMovieDb" => !matches!(kind, "Series" | "Season" | "Episode" | "MusicVideo"),
        _ => matches!(name, "TheTVDB" | GRABBER | "TheAudioDB" | "Image Extractor"),
    }
}
