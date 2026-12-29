//! The server's settings as the models read them: the dashboard's sort rules and the rating country, from the preferences.

use std::sync::Arc;

use async_trait::async_trait;
use laravel::container::singleton;

use larafin_db::{LibrarySettings, SortRules};

/// The server's settings, read by the models through `LibrarySettings`.
pub(crate) struct ServerSettings;

#[singleton(as = dyn LibrarySettings)]
pub(crate) async fn server_settings() -> laravel::Result<ServerSettings> {
    Ok(ServerSettings)
}

#[async_trait]
impl LibrarySettings for ServerSettings {
    async fn rating_country(&self) -> laravel::Result<String> {
        laravel::resolve::<larafin_preferences::Preferences>().await?.rating_country().await
    }

    fn saved_rating_country(&self) -> String {
        larafin_preferences::saved("system")["MetadataCountryCode"].as_str().unwrap_or("US").to_lowercase()
    }

    fn sort_rules(&self) -> Arc<SortRules> {
        larafin_preferences::typed::<SortRules>("system")
    }
}
