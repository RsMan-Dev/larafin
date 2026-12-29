//! The settings the models need and do not own: the server's rating country and the dashboard's sort rules. The
//! application implements the trait and registers it as a service.

use std::sync::Arc;

use async_trait::async_trait;

use crate::SortRules;

#[async_trait]
pub trait LibrarySettings: Send + Sync {
    /// The country ratings are scored in, as Jellyfin's `MetadataCountryCode`.
    async fn rating_country(&self) -> laravel::Result<String>;

    /// The same, read from its file and not through a disk: a migration runs while a test's storage is not faked yet.
    fn saved_rating_country(&self) -> String;

    /// The sort rules as saved: the same value until they are saved again.
    fn sort_rules(&self) -> Arc<SortRules>;
}

/// The sort rules of the registered settings, for a request or a job to take once at its start.
pub async fn current_sort_rules() -> laravel::Result<Arc<SortRules>> {
    Ok(laravel::resolve::<dyn LibrarySettings>().await?.sort_rules())
}
