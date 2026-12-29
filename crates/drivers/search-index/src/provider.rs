//! The `embedded` driver as the framework's search finds it, and the folder it is told to use.

use std::path::PathBuf;

use laravel::config::{Config, Env, Section};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use crate::Embedded;

#[derive(Debug, Clone, Section)]
pub struct EmbeddedSearch {
    #[env("SEARCH_EMBEDDED_PATH", default = "storage/search")]
    pub path: String,
}

/// Adds the `embedded` engine to the framework's: `SEARCH_DRIVER=embedded` searches through it.
pub struct SearchIndexServiceProvider;

impl ServiceProvider for SearchIndexServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }

    fn register(&self, app: &mut Registrar) {
        app.search().extend("embedded", async |_, _| Embedded::new(PathBuf::from(&laravel::config().section::<EmbeddedSearch>().path)));
    }
}

#[cfg(test)]
mod tests {
    use laravel::config::Env;

    use super::EmbeddedSearch;

    fn env_of(variables: &[(&str, &str)]) -> Env {
        variables.iter().copied().collect()
    }

    #[test]
    fn the_search_index_is_kept_in_storage_by_default() {
        assert_eq!(EmbeddedSearch::from_env(&env_of(&[])).path, "storage/search");
    }

    #[test]
    fn the_search_index_folder_is_read_from_the_environment() {
        assert_eq!(EmbeddedSearch::from_env(&env_of(&[("SEARCH_EMBEDDED_PATH", "index-under-test")])).path, "index-under-test");
    }
}
