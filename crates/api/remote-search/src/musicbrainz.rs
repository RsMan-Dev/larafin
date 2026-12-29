use serde_json::Value;

use larafin_metadata::{RemoteSearchResult, SearchInfo, id, premiere};

/// MusicBrainz artists as matches, with the year of the artist's life span.
pub(crate) async fn musicbrainz_artists(info: &SearchInfo) -> laravel::Result<Vec<RemoteSearchResult>> {
    let name = info.name.as_deref().unwrap_or_default().trim();
    let found = larafin_metadata::search_musicbrainz_artist(id(&info.provider_ids, "MusicBrainzArtist"), name).await?;
    Ok(found.iter().map(|a| {
        let begin = &a["life-span"]["begin"];
        RemoteSearchResult {
            name: a["name"].as_str().map(str::to_owned),
            provider_ids: a["id"].as_str().map(|i| ("MusicBrainzArtist".to_owned(), i.to_owned())).into_iter().collect(),
            production_year: larafin_metadata::year(begin),
            premiere_date: begin.as_str().and_then(premiere),
            ..Default::default()
        }
    }).collect())
}

/// MusicBrainz releases as matches, with their artist credits: the first one is the album artist.
pub(crate) async fn musicbrainz_albums(info: &SearchInfo) -> laravel::Result<Vec<RemoteSearchResult>> {
    let album_artist = info.album_artists.first().and_then(|a| a.name.as_deref()).unwrap_or_default();
    let name = info.name.as_deref().unwrap_or_default().trim();
    let found = larafin_metadata::search_musicbrainz_album(&info.provider_ids, name, album_artist).await?;
    Ok(found.iter().map(musicbrainz_album).collect())
}

fn musicbrainz_album(release: &Value) -> RemoteSearchResult {
    let artists: Vec<RemoteSearchResult> = release["artist-credit"].as_array().into_iter().flatten().map(|c| RemoteSearchResult {
        name: c["name"].as_str().map(str::to_owned),
        provider_ids: c["artist"]["id"].as_str().map(|i| ("MusicBrainzArtist".to_owned(), i.to_owned())).into_iter().collect(),
        ..Default::default()
    }).collect();
    let date = &release["date"];
    RemoteSearchResult {
        name: release["title"].as_str().map(str::to_owned),
        provider_ids: [("MusicBrainzAlbum", &release["id"]), ("MusicBrainzReleaseGroup", &release["release-group"]["id"])]
            .into_iter().filter_map(|(k, v)| Some((k.to_owned(), v.as_str()?.to_owned()))).collect(),
        production_year: larafin_metadata::year(date),
        premiere_date: date.as_str().and_then(premiere),
        album_artist: artists.first().map(|a| Box::new(a.clone())),
        artists,
        search_provider_name: String::new(),
        ..Default::default()
    }
}
