// shortcut: laravel-rust 0.3.0 has no SMTP mailer; remove when the framework ships one
use std::str::FromStr;

use laravel::config::Section;
use laravel::mail::{Email, SentMessage, Transport};
use lettre::address::Envelope;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Address, AsyncSmtpTransport, AsyncTransport, Tokio1Executor};

/// The `MAIL_*` variables of Laravel's SMTP mailer, read once at boot.
#[derive(Debug, Clone, Section)]
pub struct Smtp {
    #[env("MAIL_HOST", default = "127.0.0.1")]
    pub host: String,
    #[env("MAIL_PORT", default = 587)]
    pub port: u16,
    #[env("MAIL_USERNAME")]
    pub username: Option<String>,
    #[env("MAIL_PASSWORD")]
    pub password: Option<String>,
    /// `tls` (implicit, as on port 465), `starttls` or `none`.
    #[env("MAIL_ENCRYPTION", default = "starttls")]
    pub encryption: String,
}

/// Sends the email's raw MIME to its envelope: From, then every To, Cc and Bcc recipient.
pub struct SmtpTransport(AsyncSmtpTransport<Tokio1Executor>);

impl SmtpTransport {
    pub fn new(settings: Smtp) -> laravel::Result<Self> {
        let host = settings.host.as_str();
        let mut builder = match settings.encryption.as_str() {
            "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(host),
            "starttls" => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(host),
            "none" => Ok(AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(host)),
            other => return Err(laravel::Error::msg(format!("MAIL_ENCRYPTION `{other}` is not tls, starttls or none"))),
        }
        .map_err(|e| laravel::Error::msg(e.to_string()))?
        .port(settings.port);
        if let (Some(username), Some(password)) = (settings.username, settings.password) {
            builder = builder.credentials(Credentials::new(username, password));
        }
        Ok(Self(builder.build()))
    }
}

impl Transport for SmtpTransport {
    async fn send(&self, email: &Email) -> laravel::Result<SentMessage> {
        let address = |a: &laravel::mail::Address| Address::from_str(a.email()).map_err(|e| laravel::Error::msg(e.to_string()));
        let from = address(email.from())?;
        let to = email.to().iter().chain(email.cc()).chain(email.bcc()).map(address).collect::<laravel::Result<Vec<_>>>()?;
        let envelope = Envelope::new(Some(from), to).map_err(|e| laravel::Error::msg(e.to_string()))?;
        let raw = email.to_mime().await?;
        self.0.send_raw(&envelope, &raw).await.map_err(|e| laravel::Error::msg(e.to_string()))?;
        Ok(SentMessage::new(email.id()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(encryption: &str) -> Smtp {
        Smtp {
            host: "127.0.0.1".into(),
            port: 2525,
            username: Some("sender".into()),
            password: Some("secret".into()),
            encryption: encryption.into(),
        }
    }

    #[test]
    fn each_encryption_mode_builds_a_transport_without_connecting() {
        for mode in ["tls", "starttls", "none"] {
            assert!(SmtpTransport::new(settings(mode)).is_ok(), "{mode}");
        }
    }

    #[test]
    fn an_unknown_encryption_mode_is_refused_by_name() {
        let error = SmtpTransport::new(settings("ssl")).err().expect("ssl is not a mode");
        assert!(error.to_string().contains("MAIL_ENCRYPTION `ssl`"), "{error}");
    }
}
