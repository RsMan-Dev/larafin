//! The metadata and image providers a library can turn on, per item type, as Jellyfin's built-in plugins offer them.

/// Whether a library's options turn `provider` on for `kind`: its type options list the enabled fetchers;
/// a type the library never configured follows the server's `MetadataOptions` (`BaseItemManager.IsMetadataFetcherEnabled`).
pub fn enabled(options: Option<&serde_json::Value>, kind: &str, provider: &str) -> bool {
    let types = options.and_then(|o| o["TypeOptions"].as_array());
    match types.into_iter().flatten().find(|t| t["Type"] == kind) {
        Some(t) => t["MetadataFetchers"].as_array().is_some_and(|f| f.iter().any(|n| n == provider)),
        None => !server_disabled(kind, provider),
    }
}

/// The server's `MetadataOptions` for `kind` turn `provider` off; without them, Jellyfin's defaults.
fn server_disabled(kind: &str, provider: &str) -> bool {
    let system = larafin_preferences::saved("system");
    match system["MetadataOptions"].as_array().and_then(|all| all.iter().find(|m| m["ItemType"] == kind)) {
        Some(m) => m["DisabledMetadataFetchers"].as_array().is_some_and(|d| d.iter().any(|n| n == provider)),
        None => matches!((kind, provider), ("MusicAlbum" | "MusicArtist", "TheAudioDB") | ("MusicVideo", "The Open Movie Database")),
    }
}
