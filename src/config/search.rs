use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct EmbeddedSearch {
    #[env("SEARCH_EMBEDDED_PATH", default = "storage/search")]
    pub path: String,
}
