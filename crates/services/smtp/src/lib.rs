//! The SMTP mailer of larafin: its `MAIL_*` settings, and the transport that sends an email through them.

mod smtp;

pub use smtp::{Smtp, SmtpTransport};

/// Reads this crate's sections from `env` into `config`: the application calls it where the framework discovers its own sections.
pub fn discover(config: &mut laravel::config::Config, env: &laravel::config::Env) {
    config.discover(env!("CARGO_CRATE_NAME"), env);
}

#[cfg(test)]
mod tests {
    use super::*;
    use laravel::config::{Config, Env};

    fn env_of(variables: &[(&str, &str)]) -> Env {
        variables.iter().copied().collect()
    }

    #[test]
    fn the_smtp_section_is_not_read_until_discovered() {
        let env = env_of(&[("MAIL_HOST", "smtp.example.test")]);
        let config = Config::from_env(&env);
        assert!(config.get::<Smtp>().is_none());
    }

    #[test]
    fn discover_reads_the_mail_variables() {
        let env = env_of(&[
            ("MAIL_HOST", "smtp.example.test"),
            ("MAIL_PORT", "2525"),
            ("MAIL_USERNAME", "sender"),
            ("MAIL_ENCRYPTION", "tls"),
        ]);
        let mut config = Config::from_env(&env);
        discover(&mut config, &env);
        let smtp = config.section::<Smtp>();
        assert_eq!(smtp.host, "smtp.example.test");
        assert_eq!(smtp.port, 2525);
        assert_eq!(smtp.username.as_deref(), Some("sender"));
        assert_eq!(smtp.encryption, "tls");
    }

    #[test]
    fn discover_falls_back_to_laravel_defaults_when_variables_are_unset() {
        let env = env_of(&[]);
        let mut config = Config::from_env(&env);
        discover(&mut config, &env);
        let smtp = config.section::<Smtp>();
        assert_eq!(smtp.host, "127.0.0.1");
        assert_eq!(smtp.port, 587);
        assert_eq!(smtp.username, None);
        assert_eq!(smtp.encryption, "starttls");
    }
}
