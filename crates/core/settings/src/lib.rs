//! The sections of larafin's configuration that are read from the environment: their variables, their defaults and their problems.

mod cache;
mod database;
mod dlna;
mod filesystems;
mod server;
mod services;
mod transcoding;

use laravel::config::{Config, Env};
use laravel::foundation::ServiceProvider;

pub use dlna::Dlna;
pub use server::{Server, jellyfin_id, keep_id, server_id};
pub use services::{JELLYFIN_TMDB_KEY, Jellyfin, Sentry, Tmdb};
pub use transcoding::Transcoding;

/// Gives the application this crate's sections, read from the environment.
pub struct SettingsServiceProvider;

impl ServiceProvider for SettingsServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
    }
}

#[cfg(test)]
pub(crate) fn env_of(variables: &[(&str, &str)]) -> Env {
    variables.iter().copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_provider_loads_the_sections_of_this_crate() {
        let env = env_of(&[("FFMPEG", "encoder-under-test")]);
        let mut config = Config::from_env(&env);
        SettingsServiceProvider.config(&mut config, &env);
        assert_eq!(config.section::<Transcoding>().ffmpeg, "encoder-under-test");
        assert_eq!(config.section::<Server>().name, "Larafin");
    }

    #[test]
    fn the_provider_loads_the_configuration_functions_of_this_crate() {
        let env = env_of(&[]);
        let mut config = Config::from_env(&env);
        SettingsServiceProvider.config(&mut config, &env);
        assert_eq!(config.cache.default, "database");
    }
}
