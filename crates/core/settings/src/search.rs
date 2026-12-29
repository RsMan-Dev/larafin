use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct EmbeddedSearch {
    #[env("SEARCH_EMBEDDED_PATH", default = "storage/search")]
    pub path: String,
}

#[cfg(test)]
mod tests {
    use super::EmbeddedSearch;
    use crate::env_of;

    #[test]
    fn the_search_index_is_kept_in_storage_by_default() {
        assert_eq!(EmbeddedSearch::from_env(&env_of(&[])).path, "storage/search");
    }

    #[test]
    fn the_search_index_folder_is_read_from_the_environment() {
        assert_eq!(EmbeddedSearch::from_env(&env_of(&[("SEARCH_EMBEDDED_PATH", "index-under-test")])).path, "index-under-test");
    }
}
