//! The sections of larafin's configuration that are read from the environment: their variables, their defaults and their problems.

mod cache;
mod database;
mod dlna;
mod filesystems;
mod search;
mod server;
mod services;
mod transcoding;

pub use dlna::Dlna;
pub use search::EmbeddedSearch;
pub use server::{Server, jellyfin_id, keep_id, server_id};
pub use services::{JELLYFIN_TMDB_KEY, Jellyfin, Sentry, Tmdb};
pub use transcoding::Transcoding;

/// Reads this crate's sections from `env` into `config`: the application calls it where the framework discovers its own sections.
pub fn discover(config: &mut laravel::config::Config, env: &laravel::config::Env) {
    config.discover(env!("CARGO_CRATE_NAME"), env);
}

#[cfg(test)]
pub(crate) fn env_of(variables: &[(&str, &str)]) -> laravel::config::Env {
    variables.iter().copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use laravel::config::Config;

    #[test]
    fn discover_loads_the_sections_of_this_crate() {
        let env = env_of(&[("FFMPEG", "encoder-under-test")]);
        let mut config = Config::from_env(&env);
        discover(&mut config, &env);
        assert_eq!(config.section::<Transcoding>().ffmpeg, "encoder-under-test");
        assert_eq!(config.section::<Server>().name, "Larafin");
    }

    #[test]
    fn discover_loads_the_configuration_functions_of_this_crate() {
        let env = env_of(&[]);
        let mut config = Config::from_env(&env);
        discover(&mut config, &env);
        assert_eq!(config.cache.default, "database");
    }
}
