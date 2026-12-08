use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Sentry {
    #[env("SENTRY_DSN")]
    pub dsn: Option<String>,
}

#[derive(Debug, Clone, Section)]
pub struct Tmdb {
    #[env("TMDB_API_KEY")]
    pub key: Option<String>,
    #[env("TMDB_URL", default = "https://api.themoviedb.org/3")]
    pub url: String,
}

#[derive(Debug, Clone, Section)]
pub struct Jellyfin {
    #[env("JELLYFIN_CONFIG_DIR", default = "storage/dev/jfconfig")]
    pub config_dir: String,
    /// The folder Jellyfin sees the `media` disk under: a path there is ours without this prefix.
    #[env("JELLYFIN_MEDIA_ROOT", default = "/media")]
    pub media_root: String,
    /// Jellyfin's folder of `system.xml`, `encoding.xml`…; empty for `config/` under `config_dir`, as in its Docker image.
    #[env("JELLYFIN_SETTINGS_DIR", default = "")]
    pub settings_dir: String,
}
