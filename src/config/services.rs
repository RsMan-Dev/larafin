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
