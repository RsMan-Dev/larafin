//! Search engines that larafin adds to the framework's.
use std::path::PathBuf;

use laravel::container::Container;
use laravel::search::EngineDefinition;

use crate::config::search::EmbeddedSearch;

pub mod facets;

/// The factory the application registers as `embedded`, reading the folder from `SEARCH_EMBEDDED_PATH`.
pub async fn engine(_: Container, _: EngineDefinition) -> laravel::Result<larafin_search_index::Embedded> {
    larafin_search_index::Embedded::new(PathBuf::from(laravel::config().section::<EmbeddedSearch>().path.clone()))
}
