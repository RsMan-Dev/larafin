use laravel::config::Section;

/// Identity shown to Jellyfin clients; keep Jellyfin's ServerId after an import so apps stay paired.
#[derive(Debug, Clone, Section)]
pub struct Server {
    #[env("SERVER_ID", default = "00000000000000000000000000000000")]
    pub id: String,
    #[env("SERVER_NAME", default = "Larafin")]
    pub name: String,
}
