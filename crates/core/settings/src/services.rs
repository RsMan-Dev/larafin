use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Sentry {
    #[env("SENTRY_DSN")]
    pub dsn: Option<String>,
}

/// Jellyfin's public key (TmdbUtils.ApiKey), used when none is configured.
pub const JELLYFIN_TMDB_KEY: &str = "4219e299c89411838049ab0dab19ebd5";

#[derive(Debug, Clone, Section)]
pub struct Tmdb {
    /// Optional: unset or blank, Jellyfin's public key is used.
    #[env("TMDB_API_KEY", default = JELLYFIN_TMDB_KEY.to_string())]
    pub key: String,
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

#[cfg(test)]
mod tests {
    use super::{JELLYFIN_TMDB_KEY, Jellyfin, Sentry, Tmdb};
    use crate::env_of;

    #[test]
    fn sentry_is_off_without_a_dsn() {
        assert!(Sentry::from_env(&env_of(&[])).dsn.is_none());
    }

    #[test]
    fn sentry_reads_its_dsn() {
        assert_eq!(Sentry::from_env(&env_of(&[("SENTRY_DSN", "https://sentry.test/1")])).dsn.as_deref(), Some("https://sentry.test/1"));
    }

    #[test]
    fn tmdb_uses_jellyfins_public_key_by_default() {
        assert_eq!(Tmdb::from_env(&env_of(&[])).key, JELLYFIN_TMDB_KEY);
    }

    #[test]
    fn a_blank_tmdb_key_is_jellyfins_public_key() {
        assert_eq!(Tmdb::from_env(&env_of(&[("TMDB_API_KEY", "")])).key, JELLYFIN_TMDB_KEY);
    }

    #[test]
    fn tmdb_url_is_read_from_the_environment() {
        assert_eq!(Tmdb::from_env(&env_of(&[("TMDB_URL", "https://tmdb.test/3")])).url, "https://tmdb.test/3");
    }

    #[test]
    fn jellyfins_config_folder_is_storage_dev_by_default() {
        let jellyfin = Jellyfin::from_env(&env_of(&[]));
        assert_eq!((jellyfin.config_dir.as_str(), jellyfin.media_root.as_str(), jellyfin.settings_dir.as_str()), ("storage/dev/jfconfig", "/media", ""));
    }

    #[test]
    fn jellyfins_media_root_is_read_from_the_environment() {
        assert_eq!(Jellyfin::from_env(&env_of(&[("JELLYFIN_MEDIA_ROOT", "/library")])).media_root, "/library");
    }
}
