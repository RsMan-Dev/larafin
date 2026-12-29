//! The server's settings, as the dashboard edits them.
//! Settings we do not act on are stored on the local disk as sent and read back.

use laravel::container::Inject;
use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::validation::Valid;
use serde::Serialize;
use serde_json::Value;

use larafin_configuration::{BrandingOptions, BrandingOptionsDto, EncodingOptions, LiveTvOptions, MetadataConfiguration, MetadataOptions, NetworkConfiguration, ServerConfiguration, XbmcMetadataOptions};
use larafin_db::{AdminPolicy, User};
use larafin_json::Json;
use larafin_preferences::{Preferences, sent};

/// `GET /System/Configuration`: the stored section over Jellyfin's defaults.
pub async fn show(Authenticated(_): Authenticated<User>, prefs: Inject<Preferences>) -> laravel::Result<Json<ServerConfiguration>> {
    Ok(Json(serde_json::from_value(prefs.section("system").await?)?))
}

/// `GET /System/Configuration/{key}`
// Value: a dashboard section, sent as stored (see `section`).
pub async fn show_named(Authenticated(_): Authenticated<User>, Params(key): Params<String>, prefs: Inject<Preferences>) -> laravel::Result<Json<Value>> {
    Ok(Json(prefs.section(&key).await?))
}

// Value: a dashboard section is stored with whatever keys the client sends.
async fn store(prefs: &Preferences, me: &User, key: &str, body: Value) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    if key.eq_ignore_ascii_case("branding") {
        // Jellyfin's UpdateBrandingConfiguration takes only these three and keeps the rest, the splash screen file.
        let mut stored = prefs.section("branding").await?;
        for name in ["LoginDisclaimer", "CustomCss", "SplashscreenEnabled"] {
            stored[name] = body.get(name).cloned().unwrap_or(if name == "SplashscreenEnabled" { Value::Bool(false) } else { Value::Null });
        }
        prefs.save(key, &stored).await?;
        return Ok(NoContent);
    }
    prefs.save(key, &body).await?;
    if key.eq_ignore_ascii_case("livetv") {
        larafin_live_tv::Options::load().await?.ensure_libraries().await?;
    }
    Ok(NoContent)
}

/// `POST /System/Configuration`
pub async fn update(Authenticated(me): Authenticated<User>, prefs: Inject<Preferences>, Valid(body): Valid<ServerConfiguration>) -> laravel::Result<NoContent> {
    store(&prefs, &me, "system", sent(body)?).await
}

/// `GET` and `POST /System/Configuration/{key}` for the sections the dashboard edits, typed; other keys stay free-form.
macro_rules! sections {
    ($($key:literal: $type:ty => $show:ident, $update:ident;)*) => {$(
        pub async fn $show(Authenticated(_): Authenticated<User>, prefs: Inject<Preferences>) -> laravel::Result<Json<$type>> {
            Ok(Json(serde_json::from_value(prefs.section($key).await?)?))
        }

        pub async fn $update(Authenticated(me): Authenticated<User>, prefs: Inject<Preferences>, Valid(body): Valid<$type>) -> laravel::Result<NoContent> {
            store(&prefs, &me, $key, sent(body)?).await
        }
    )*};
}

sections! {
    "encoding": EncodingOptions => encoding, update_encoding;
    "network": NetworkConfiguration => network, update_network;
    "metadata": MetadataConfiguration => metadata, update_metadata;
    "xbmcmetadata": XbmcMetadataOptions => xbmc_metadata, update_xbmc_metadata;
    "livetv": LiveTvOptions => live_tv, update_live_tv;
    "webtheme": WebTheme => web_theme_section, update_web_theme;
}

/// `GET /System/Configuration/Branding`: the whole section, where the DTO taken by its `POST` lacks the splash screen file.
pub async fn branding(Authenticated(_): Authenticated<User>, prefs: Inject<Preferences>) -> laravel::Result<Json<BrandingOptions>> {
    Ok(Json(serde_json::from_value(prefs.section("branding").await?)?))
}

/// `POST /System/Configuration/Branding`
pub async fn update_branding(Authenticated(me): Authenticated<User>, prefs: Inject<Preferences>, Valid(body): Valid<BrandingOptionsDto>) -> laravel::Result<NoContent> {
    store(&prefs, &me, "branding", sent(body)?).await
}

/// The web UI's theme (`webtheme` section), a larafin addition: `jellyfin` or `elegantfin`.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct WebTheme {
    theme: Option<String>,
}

/// `POST /System/Configuration/{key}`
pub async fn update_named(Authenticated(me): Authenticated<User>, prefs: Inject<Preferences>, Params(key): Params<String>, Json(body): Json<serde_json::Map<String, Value>>) -> laravel::Result<NoContent> {
    store(&prefs, &me, &key, Value::Object(body)).await
}

/// `GET /System/Configuration/MetadataOptions/Default`: no fetchers or savers to order.
pub async fn metadata_options(Authenticated(_): Authenticated<User>) -> Json<MetadataOptions> {
    Json(MetadataOptions { disabled_metadata_savers: Some(Vec::new()), local_metadata_reader_order: Some(Vec::new()), disabled_metadata_fetchers: Some(Vec::new()),
        metadata_fetcher_order: Some(Vec::new()), disabled_image_fetchers: Some(Vec::new()), image_fetcher_order: Some(Vec::new()), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every default section reads into its type, so a typed `GET` never fails on a value Jellyfin wrote.
    #[test]
    fn defaults_read_into_their_types() {
        let all: Value = serde_json::from_str(include_str!("../../../../resources/jellyfin/configuration.json")).unwrap();
        serde_json::from_value::<ServerConfiguration>(all["system"].clone()).unwrap();
        serde_json::from_value::<EncodingOptions>(all["encoding"].clone()).unwrap();
        serde_json::from_value::<NetworkConfiguration>(all["network"].clone()).unwrap();
        serde_json::from_value::<MetadataConfiguration>(all["metadata"].clone()).unwrap();
        serde_json::from_value::<XbmcMetadataOptions>(all["xbmcmetadata"].clone()).unwrap();
        serde_json::from_value::<BrandingOptionsDto>(all["branding"].clone()).unwrap();
    }
}
