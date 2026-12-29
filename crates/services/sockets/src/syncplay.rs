//! The sockets as SyncPlay's groups send through them: the contract `SyncPlay` takes.

use std::sync::Arc;

use laravel::container::{Inject, singleton};
use larafin_syncplay::Sender;
use serde_json::value::RawValue;

use crate::registry::Sockets;

struct SyncplaySender {
    sockets: Arc<Sockets>,
}

impl Sender for SyncplaySender {
    fn send(&self, session: i64, kind: &str, body: &RawValue) {
        self.sockets.send(session, kind, body);
    }

    fn connected(&self, session: i64) -> bool {
        self.sockets.connected(session)
    }
}

#[singleton(as = dyn Sender)]
async fn syncplay_sender(sockets: Inject<Sockets>) -> laravel::Result<SyncplaySender> {
    Ok(SyncplaySender { sockets: sockets.into() })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use laravel::str::Uuid;
    use larafin_syncplay::Sender;
    use serde_json::value::RawValue;

    use super::SyncplaySender;
    use crate::fixtures::drain;
    use crate::registry::Sockets;

    #[test]
    fn syncplay_sends_its_body_through_the_open_socket() {
        let sockets = Arc::new(Sockets::default());
        let (_, mut outbox) = sockets.open(1, Uuid::from_u128(10), false);
        let sender = SyncplaySender { sockets: sockets.clone() };
        let body = RawValue::from_string(r#"{"GroupId":"g"}"#.to_owned()).unwrap();

        sender.send(1, "SyncPlayGroupUpdate", &body);

        let sent = drain(&mut outbox);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["MessageType"], "SyncPlayGroupUpdate");
        assert_eq!(sent[0]["Data"]["GroupId"], "g");
    }

    #[test]
    fn syncplay_reports_a_session_as_connected_only_while_its_socket_is_open() {
        let sockets = Arc::new(Sockets::default());
        let sender = SyncplaySender { sockets: sockets.clone() };
        let (out, _outbox) = sockets.open(1, Uuid::from_u128(10), false);
        assert!(sender.connected(1));

        sockets.close(1, &out);

        assert!(!sender.connected(1));
    }
}
