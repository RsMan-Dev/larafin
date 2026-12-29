//! The registry of open sockets, by session: the entry each socket opens and closes, and who is connected.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use laravel::container::singleton;
use laravel::str::Uuid;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

/// One open socket: its user, whether it is larafin's own web client, and the way out.
pub(crate) struct Open {
    pub(crate) user: Uuid,
    pub(crate) web: bool,
    pub(crate) out: UnboundedSender<String>,
}

/// The open sockets by session (device row) id. One instance serves every request and task, so the state is a field here.
#[derive(Default)]
pub struct Sockets {
    open: Mutex<HashMap<i64, Open>>,
}

#[singleton]
async fn sockets() -> laravel::Result<Sockets> {
    Ok(Sockets::default())
}

impl Sockets {
    pub(crate) fn lock(&self) -> MutexGuard<'_, HashMap<i64, Open>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Opens the session's entry, which replaces the socket it had. `out` sends on this socket and is what `close` checks;
    /// the receiver is what the socket writes to its client, in order.
    pub fn open(&self, session: i64, user: Uuid, web: bool) -> (UnboundedSender<String>, UnboundedReceiver<String>) {
        let (out, outbox) = unbounded_channel();
        self.lock().insert(session, Open { user, web, out: out.clone() });
        (out, outbox)
    }

    /// Closes the session's entry only while it is still the one `out` opened: a reconnection of the same device has
    /// replaced it, and that socket must stay open. True when this closed the entry.
    pub fn close(&self, session: i64, out: &UnboundedSender<String>) -> bool {
        let mut open = self.lock();
        let same = open.get(&session).is_some_and(|known| known.out.same_channel(out));
        if same {
            open.remove(&session);
        }
        same
    }

    /// The open sessions, with their user.
    pub fn sessions(&self) -> Vec<(i64, Uuid)> {
        self.lock().iter().map(|(id, open)| (*id, open.user)).collect()
    }

    pub fn connected(&self, session: i64) -> bool {
        self.lock().contains_key(&session)
    }
}

#[cfg(test)]
mod tests {
    use laravel::str::Uuid;

    use super::Sockets;

    #[test]
    fn an_opened_session_is_connected() {
        let sockets = Sockets::default();
        let _socket = sockets.open(1, Uuid::from_u128(10), false);

        assert!(sockets.connected(1));
    }

    #[test]
    fn a_session_never_opened_is_not_connected() {
        let sockets = Sockets::default();

        assert!(!sockets.connected(1));
    }

    #[test]
    fn close_removes_the_entry_of_its_own_socket() {
        let sockets = Sockets::default();
        let (out, _outbox) = sockets.open(1, Uuid::from_u128(10), false);

        assert!(sockets.close(1, &out));
        assert!(!sockets.connected(1));
    }

    #[test]
    fn close_of_a_replaced_socket_keeps_the_new_one() {
        let sockets = Sockets::default();
        let (old, _old_outbox) = sockets.open(1, Uuid::from_u128(10), false);
        let (_new, mut new_outbox) = sockets.open(1, Uuid::from_u128(10), false);

        assert!(!sockets.close(1, &old));
        assert!(sockets.connected(1));
        assert!(sockets.send(1, "KeepAlive", ()));
        assert!(new_outbox.try_recv().is_ok());
    }

    #[test]
    fn close_of_an_unknown_session_returns_false() {
        let sockets = Sockets::default();
        let (out, _outbox) = sockets.open(2, Uuid::from_u128(10), false);

        assert!(!sockets.close(1, &out));
        assert!(sockets.connected(2));
    }

    #[test]
    fn sessions_lists_each_open_session_with_its_user() {
        let sockets = Sockets::default();
        let _first = sockets.open(1, Uuid::from_u128(10), false);
        let _second = sockets.open(2, Uuid::from_u128(11), true);

        let mut sessions = sockets.sessions();
        sessions.sort_by_key(|(id, _)| *id);

        assert_eq!(sessions, vec![(1, Uuid::from_u128(10)), (2, Uuid::from_u128(11))]);
    }

    #[test]
    fn sessions_of_an_empty_registry_is_empty() {
        let sockets = Sockets::default();

        assert!(sockets.sessions().is_empty());
    }

    #[test]
    fn a_closed_session_is_no_longer_listed() {
        let sockets = Sockets::default();
        let (out, _outbox) = sockets.open(1, Uuid::from_u128(10), false);

        sockets.close(1, &out);

        assert!(sockets.sessions().is_empty());
    }
}
