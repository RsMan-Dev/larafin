//! The SMTP mailer of larafin: its `MAIL_*` settings, and the transport that sends an email through them.

mod smtp;

use laravel::config::mail::MailerConfig;
use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

pub use smtp::{Smtp, SmtpTransport};

/// Adds the `smtp` mailer to the framework's: `MAIL_MAILER=smtp` sends through it.
pub struct SmtpServiceProvider;

impl ServiceProvider for SmtpServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        config.discover(env!("CARGO_CRATE_NAME"), env);
        config.mail.add_mailer("smtp", MailerConfig::custom("smtp"));
    }

    fn register(&self, app: &mut Registrar) {
        app.mail().extend("smtp", async |_, _| SmtpTransport::new(laravel::config().section::<Smtp>().clone()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_of(variables: &[(&str, &str)]) -> Env {
        variables.iter().copied().collect()
    }

    #[test]
    fn the_smtp_section_is_not_read_without_the_provider() {
        let env = env_of(&[("MAIL_HOST", "smtp.example.test")]);
        let config = Config::from_env(&env);
        assert!(config.get::<Smtp>().is_none());
    }

    #[test]
    fn the_provider_reads_the_mail_variables() {
        let env = env_of(&[
            ("MAIL_HOST", "smtp.example.test"),
            ("MAIL_PORT", "2525"),
            ("MAIL_USERNAME", "sender"),
            ("MAIL_ENCRYPTION", "tls"),
        ]);
        let mut config = Config::from_env(&env);
        SmtpServiceProvider.config(&mut config, &env);
        let smtp = config.section::<Smtp>();
        assert_eq!(smtp.host, "smtp.example.test");
        assert_eq!(smtp.port, 2525);
        assert_eq!(smtp.username.as_deref(), Some("sender"));
        assert_eq!(smtp.encryption, "tls");
    }

    #[test]
    fn the_provider_falls_back_to_laravel_defaults_when_variables_are_unset() {
        let env = env_of(&[]);
        let mut config = Config::from_env(&env);
        SmtpServiceProvider.config(&mut config, &env);
        let smtp = config.section::<Smtp>();
        assert_eq!(smtp.host, "127.0.0.1");
        assert_eq!(smtp.port, 587);
        assert_eq!(smtp.username, None);
        assert_eq!(smtp.encryption, "starttls");
    }
}
