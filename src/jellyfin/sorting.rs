//! The dashboard's sort rules (`SortRemoveWords`, `SortRemoveCharacters`, `SortReplaceCharacters`), which Jellyfin
//! applies to every sort name it computes, and the server's settings as the models read them.

use std::sync::{Arc, RwLock};

use async_trait::async_trait;
use laravel::container::singleton;

use crate::models::{LibrarySettings, SortRules};

static RULES: RwLock<Option<Arc<SortRules>>> = RwLock::new(None);

/// The rules as saved, read once until the system section is saved again.
pub fn rules() -> Arc<SortRules> {
    if let Some(rules) = RULES.read().unwrap_or_else(|e| e.into_inner()).clone() {
        return rules;
    }
    let rules: Arc<SortRules> = Arc::new(serde_json::from_value(crate::jellyfin::access::saved("system").as_ref().clone()).unwrap_or_default());
    *RULES.write().unwrap_or_else(|e| e.into_inner()) = Some(rules.clone());
    rules
}

pub fn forget() {
    *RULES.write().unwrap_or_else(|e| e.into_inner()) = None;
}

/// The server's settings, read by the models through `LibrarySettings`.
pub struct ServerSettings;

#[singleton(as = dyn LibrarySettings)]
async fn server_settings() -> laravel::Result<ServerSettings> {
    Ok(ServerSettings)
}

#[async_trait]
impl LibrarySettings for ServerSettings {
    async fn rating_country(&self) -> laravel::Result<String> {
        crate::jellyfin::api::localization::rating_country().await
    }

    fn sort_rules(&self) -> Arc<SortRules> {
        rules()
    }
}
