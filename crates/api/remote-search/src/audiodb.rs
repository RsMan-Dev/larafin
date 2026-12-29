use larafin_metadata::{RemoteSearchResult, SearchInfo};

/// TheAudioDB artists as matches: their text, thumbnail, English biography and founding year.
pub(crate) async fn audiodb_artists(info: &SearchInfo) -> laravel::Result<Vec<RemoteSearchResult>> {
    let name = info.name.as_deref().unwrap_or_default().trim();
    let found = larafin_metadata::search_audiodb_artist(&info.provider_ids, name).await?;
    Ok(found.iter().map(|a| RemoteSearchResult {
        name: a.text("strArtist").map(str::to_owned),
        provider_ids: [("AudioDbArtist", "idArtist"), ("MusicBrainzArtist", "strMusicBrainzID")].into_iter().filter_map(|(k, f)| Some((k.to_owned(), a.text(f)?.to_owned()))).collect(),
        production_year: a.text("intFormedYear").and_then(|y| y.parse().ok()),
        image_url: a.text("strArtistThumb").map(str::to_owned),
        overview: a.text("strBiographyEN").map(larafin_metadata::strip_html).filter(|o| !o.is_empty()),
        ..Default::default()
    }).collect())
}
