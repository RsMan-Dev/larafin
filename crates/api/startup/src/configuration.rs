//! The wizard's language step: the server's name, its UI culture and its metadata country and language.

use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::validation::{Valid, ValidatesRequest};
use serde::Serialize;

use larafin_accounts::open;
use larafin_configuration::ServerConfiguration;
use larafin_json::Json;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct StartupConfiguration {
    server_name: String,
    #[serde(rename = "UICulture")]
    ui_culture: Option<String>,
    metadata_country_code: Option<String>,
    preferred_metadata_language: Option<String>,
}

/// `GET /Startup/Configuration`
pub async fn configuration(request: Request) -> laravel::Result<Json<StartupConfiguration>> {
    open(&request).await?;
    let system: ServerConfiguration = serde_json::from_value(laravel::resolve::<larafin_preferences::Preferences>().await?.section("system").await?)?;
    Ok(Json(StartupConfiguration { server_name: system.server_name.unwrap_or_default(), ui_culture: system.ui_culture, metadata_country_code: system.metadata_country_code, preferred_metadata_language: system.preferred_metadata_language }))
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct LanguageUpdate {
    server_name: Option<String>,
    #[serde(rename = "UICulture")]
    ui_culture: Option<String>,
    metadata_country_code: Option<String>,
    preferred_metadata_language: Option<String>,
}

impl ValidatesRequest for LanguageUpdate {
    async fn authorize(request: &Request) -> laravel::Result<bool> {
        open(request).await?;
        Ok(true)
    }
}

/// `POST /Startup/Configuration`: the three language fields, into the system settings.
pub async fn update_configuration(Valid(body): Valid<LanguageUpdate>) -> laravel::Result<NoContent> {
    let mut system = laravel::resolve::<larafin_preferences::Preferences>().await?.section("system").await?;
    // Jellyfin writes every field, an omitted one as an empty string.
    for (key, value) in [("ServerName", body.server_name), ("UICulture", body.ui_culture), ("MetadataCountryCode", body.metadata_country_code), ("PreferredMetadataLanguage", body.preferred_metadata_language)] {
        system[key] = value.unwrap_or_default().into();
    }
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("system", &system).await?;
    Ok(NoContent)
}
