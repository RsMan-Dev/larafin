//! The branding the web client reads: its configuration, its stylesheet and the manifest of the web app.

use laravel::prelude::*;
use serde::Serialize;

use larafin_json::Json;
use larafin_media_answers::media;
use larafin_openapi::UseApi;

/// `GET /Branding/Configuration`: what the dashboard's branding page stored.
pub async fn branding() -> laravel::Result<Json<larafin_configuration::BrandingOptionsDto>> {
    Ok(Json(serde_json::from_value(laravel::resolve::<larafin_preferences::Preferences>().await?.section("branding").await?)?))
}

pub async fn css() -> laravel::Result<UseApi<Response, media::Css>> {
    let css = laravel::resolve::<larafin_preferences::Preferences>().await?.section("branding").await?["CustomCss"].as_str().unwrap_or_default().to_owned();
    Ok(([(http::header::CONTENT_TYPE, "text/css")], css).into_response().into())
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct WebManifest {
    name: &'static str,
    short_name: &'static str,
    /// Relative to `/web/`, where our home page answers: an empty value opens it.
    start_url: &'static str,
    display: &'static str,
}

/// `GET /web/manifest.json`: the fields of jellyfin-web's manifest that clients read.
pub async fn web_manifest() -> Json<WebManifest> {
    Json(WebManifest { name: "Jellyfin", short_name: "Jellyfin", start_url: "", display: "standalone" })
}
