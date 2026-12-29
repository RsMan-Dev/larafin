//! What an extension sends out: a message to the web clients, and an e-mail.

use laravel::str::Uuid;
use larafin_sockets::Sockets;

use crate::bindings::larafin::extension::types::Mail;
use crate::host::state::State;

impl State {
    pub(crate) async fn notify(&mut self, user: Option<String>, data: String) {
        let message = Message { extension: &self.id, data };
        let sockets = match laravel::resolve::<Sockets>().await {
            Ok(sockets) => sockets,
            Err(error) => {
                tracing::error!(%error, extension = &*self.id, "message not sent");
                return;
            }
        };
        sockets.send_web(user.and_then(|u| Uuid::parse_str(&u).ok()), "ExtensionMessage", message);
    }

    pub(crate) async fn send_mail(&mut self, mail: Mail) -> Result<(), String> {
        if !self.permissions.iter().any(|p| p == "mail") {
            return Err("permission mail required".into());
        }
        if mail.to.is_empty() || mail.to.len() > 50 {
            return Err("an e-mail needs 1 to 50 recipients".into());
        }
        if let Some(bad) = mail.to.iter().find(|to| !valid_address(to)) {
            return Err(format!("`{bad}` is not an e-mail address"));
        }
        if mail.subject.is_empty() || mail.subject.chars().count() > 200 || mail.subject.contains(['\r', '\n']) {
            return Err("the subject is 1 to 200 characters on one line".into());
        }
        if mail.html.len() + mail.text.len() > 1 << 20 {
            return Err("the e-mail body is over 1 MB".into());
        }
        let config = laravel::config();
        if config.mail.mailers.get(&config.mail.default).is_none_or(|mailer| mailer.driver() == "log") {
            return Err("no mail transport configured".into());
        }
        let message = laravel::mail::Message::new().subject(mail.subject).html(mail.html).text(mail.text);
        // One message per recipient: no one sees the others' addresses. A failure doesn't stop the rest.
        let mut failed = Vec::new();
        for to in &mail.to {
            if let Err(e) = laravel::mail::to(to.as_str()).send(message.clone()).await {
                failed.push(e.to_string());
            }
        }
        match failed.first() {
            Some(e) => Err(format!("{} of {} e-mails failed: {e}", failed.len(), mail.to.len())),
            None => Ok(()),
        }
    }
}

/// One `@`, a local part and dotted domain labels, without spaces or brackets.
pub(crate) fn valid_address(address: &str) -> bool {
    let Some((local, domain)) = address.split_once('@') else { return false };
    let plain = |s: &str| !s.chars().any(|c| c.is_whitespace() || c.is_control() || "<>\"(),;:[]\\@".contains(c));
    !local.is_empty() && plain(local) && domain.contains('.') && domain.split('.').all(|label| !label.is_empty() && plain(label))
}

/// What the web client of an extension receives through the socket.
#[derive(serde::Serialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Message<'a> {
    extension: &'a str,
    data: String,
}
