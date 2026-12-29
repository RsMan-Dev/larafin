//! The metadata language: the server's preferred one, or a library's own.

use serde_json::Value;

pub async fn language() -> laravel::Result<String> {
    let system = laravel::resolve::<larafin_preferences::Preferences>().await?.section("system").await?;
    Ok(system["PreferredMetadataLanguage"].as_str().filter(|l| !l.is_empty()).unwrap_or("en").to_owned())
}

/// The language of a library's metadata, else the server's.
pub async fn library_language(options: Option<&Value>) -> laravel::Result<String> {
    match options.and_then(|o| o["PreferredMetadataLanguage"].as_str()).filter(|l| !l.is_empty()) {
        Some(language) => Ok(language.to_owned()),
        None => language().await,
    }
}

