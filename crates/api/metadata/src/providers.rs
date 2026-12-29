use laravel::prelude::*;
use serde::Serialize;

use larafin_db::User;
use larafin_json::Json;

use crate::lookup::visible_by_id;

pub(crate) const PROVIDER: &str = "TheMovieDb";

pub(crate) const OMDB: &str = "The Open Movie Database";

pub(crate) const AUDIODB: &str = "TheAudioDB";

/// `GET /items/{id}/remote_images/providers`: the providers of the item's kind, configured or not.
pub async fn providers(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Vec<Provider>>> {
    Ok(Json(provider_list(&visible_by_id(&id, &user).await?.kind)))
}

/// The providers Jellyfin has for each kind of item, with the image types each one supports.
pub(crate) fn provider_list(kind: &str) -> Vec<Provider> {
    let list: &[(&str, &[&str])] = match kind {
        "Movie" | "Trailer" => &[(PROVIDER, &["Primary", "Backdrop", "Logo", "Thumb"]), (OMDB, &["Primary"])],
        "Series" => &[(PROVIDER, &["Primary", "Backdrop", "Logo", "Thumb"])],
        "Season" | "Person" => &[(PROVIDER, &["Primary"])],
        "Episode" => &[(PROVIDER, &["Primary"]), (OMDB, &["Primary"])],
        "BoxSet" => &[(PROVIDER, &["Primary", "Backdrop", "Thumb"])],
        "MusicArtist" => &[(AUDIODB, &["Primary", "Logo", "Banner", "Backdrop"])],
        "MusicAlbum" => &[(AUDIODB, &["Primary", "Disc"])],
        _ => &[],
    };
    list.iter().map(|&(name, supported_images)| Provider { name, supported_images }).collect()
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Provider {
    pub(crate) name: &'static str,
    pub(crate) supported_images: &'static [&'static str],
}
