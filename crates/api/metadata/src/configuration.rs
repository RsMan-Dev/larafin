use laravel::config::Section;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use larafin_db::User;
use larafin_json::Json;
use larafin_metadata::fetch;
use larafin_settings::Tmdb;

/// The image part of TMDB's configuration, as Jellyfin's TMDb plugin serves it.
#[derive(Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all(serialize = "PascalCase"))]
#[schemars(rename_all = "PascalCase")]
pub struct ImageConfig {
    base_url: String,
    secure_base_url: String,
    backdrop_sizes: Vec<String>,
    logo_sizes: Vec<String>,
    poster_sizes: Vec<String>,
    profile_sizes: Vec<String>,
    still_sizes: Vec<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
pub(crate) struct ClientConfig {
    images: ImageConfig,
}

pub async fn client_configuration(Authenticated(_): Authenticated<User>, tmdb: Section<Tmdb>) -> laravel::Result<Json<ImageConfig>> {
    let config: ClientConfig = serde_json::from_value(fetch(&tmdb, "configuration", &[]).await?).map_err(|_| laravel::abort(502))?;
    Ok(Json(config.images))
}
