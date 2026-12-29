use laravel::http::client;
use serde_json::Value;

use larafin_db::Item;
use larafin_settings::Tmdb;

use crate::providers::{AUDIODB, OMDB, PROVIDER};
use crate::remote_image::RemoteImage;
use crate::tmdb::tmdb_images;

/// The pictures one provider has for the item; a provider that fails is logged by the caller and gives none.
pub(crate) async fn provider_images(name: &str, item: &Item, tmdb: &Tmdb, preferred: &str) -> laravel::Result<Vec<RemoteImage>> {
    match name {
        PROVIDER => tmdb_images(item, tmdb, preferred).await,
        OMDB => omdb_images(item).await,
        _ => audiodb_images(item).await,
    }
}

/// The Open Movie Database poster of the item's IMDb id, when it has one.
async fn omdb_images(item: &Item) -> laravel::Result<Vec<RemoteImage>> {
    let Some(imdb) = item.provider_ids.as_deref().and_then(|p| p.get("Imdb")).filter(|i| i.chars().all(|c| c.is_ascii_alphanumeric())) else { return Ok(vec![]) };
    let response = client::get(format!("https://www.omdbapi.com?apikey=2c9d9507&plot=full&r=json&i={imdb}")).await.map_err(|_| laravel::abort(502))?;
    if !response.successful() {
        return Err(laravel::abort(502));
    }
    let found = response.json::<Value>().map_err(|_| laravel::abort(502))?;
    Ok(found["Poster"].as_str().filter(|p| !p.is_empty() && *p != "N/A").map(|p| RemoteImage::new(OMDB, Some(p.to_owned()), "Primary")).into_iter().collect())
}

/// TheAudioDB's pictures of a music artist or album, from its MusicBrainz id.
async fn audiodb_images(item: &Item) -> laravel::Result<Vec<RemoteImage>> {
    let ids = item.provider_ids.as_deref().cloned().unwrap_or_default();
    Ok(larafin_metadata::music_providers::images(&item.kind, &ids).await?.into_iter().map(|(kind, url)| RemoteImage::new(AUDIODB, Some(url), kind)).collect())
}
