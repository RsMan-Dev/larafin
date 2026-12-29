//! What the sockets send: one session's message, a user's devices, every session, or larafin's own web clients.

use laravel::str::Uuid;
use serde::Serialize;

use crate::envelope::message;
use crate::registry::Sockets;

impl Sockets {
    /// Sends to one session; false when it has no socket open.
    pub fn send(&self, session: i64, kind: &str, data: impl Serialize) -> bool {
        let Some(text) = message(kind, data) else { return false };
        self.lock().get(&session).is_some_and(|open| open.out.send(text).is_ok())
    }

    /// Sends to every open session of a user.
    pub fn send_to_user(&self, user: Uuid, kind: &str, data: impl Serialize) {
        let Some(text) = message(kind, data) else { return };
        self.lock().values().filter(|open| open.user == user).for_each(|open| drop(open.out.send(text.clone())));
    }

    /// Sends to every open session, whoever its user (server-wide notices such as a restart or a library change).
    pub fn send_all(&self, kind: &str, data: impl Serialize) {
        let Some(text) = message(kind, data) else { return };
        self.lock().values().for_each(|open| drop(open.out.send(text.clone())));
    }

    /// Sends a message Jellyfin does not have to larafin's own web clients, those of `user` or all: the Jellyfin apps' SDK fails
    /// on a type it does not know, which ends the app.
    pub fn send_web(&self, user: Option<Uuid>, kind: &str, data: impl Serialize) {
        let Some(text) = message(kind, data) else { return };
        let open = self.lock();
        open.values().filter(|open| open.web && user.is_none_or(|user| open.user == user)).for_each(|open| drop(open.out.send(text.clone())));
    }
}

#[cfg(test)]
mod tests {
    use laravel::str::Uuid;
    use serde_json::json;

    use crate::fixtures::drain;
    use crate::registry::Sockets;

    fn user(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    #[test]
    fn send_reaches_only_its_session() {
        let sockets = Sockets::default();
        let (_, mut first) = sockets.open(1, user(10), false);
        let (_, mut second) = sockets.open(2, user(10), false);

        assert!(sockets.send(1, "Play", json!({ "Id": 1 })));

        assert_eq!(drain(&mut first).len(), 1);
        assert!(drain(&mut second).is_empty());
    }

    #[test]
    fn send_to_an_unknown_session_returns_false() {
        let sockets = Sockets::default();
        let (_, mut outbox) = sockets.open(1, user(10), false);

        assert!(!sockets.send(2, "Play", ()));

        assert!(drain(&mut outbox).is_empty());
    }

    #[test]
    fn send_after_close_returns_false() {
        let sockets = Sockets::default();
        let (out, _outbox) = sockets.open(1, user(10), false);
        sockets.close(1, &out);

        assert!(!sockets.send(1, "Play", ()));
    }

    #[test]
    fn send_to_user_reaches_every_device_of_that_user() {
        let sockets = Sockets::default();
        let (_, mut phone) = sockets.open(1, user(10), false);
        let (_, mut tv) = sockets.open(2, user(10), false);

        sockets.send_to_user(user(10), "UserDataChanged", ());

        assert_eq!(drain(&mut phone).len(), 1);
        assert_eq!(drain(&mut tv).len(), 1);
    }

    #[test]
    fn send_to_user_does_not_reach_other_users() {
        let sockets = Sockets::default();
        let (_, mut mine) = sockets.open(1, user(10), false);
        let (_, mut theirs) = sockets.open(2, user(11), false);

        sockets.send_to_user(user(10), "UserDataChanged", ());

        assert_eq!(drain(&mut mine).len(), 1);
        assert!(drain(&mut theirs).is_empty());
    }

    #[test]
    fn send_all_reaches_every_open_session() {
        let sockets = Sockets::default();
        let (_, mut first) = sockets.open(1, user(10), false);
        let (_, mut second) = sockets.open(2, user(11), true);

        sockets.send_all("ServerRestarting", ());

        assert_eq!(drain(&mut first)[0]["MessageType"], "ServerRestarting");
        assert_eq!(drain(&mut second)[0]["MessageType"], "ServerRestarting");
    }

    #[test]
    fn send_all_with_no_open_session_sends_nothing() {
        let sockets = Sockets::default();

        sockets.send_all("ServerRestarting", ());
        let (_, mut later) = sockets.open(1, user(10), false);

        assert!(drain(&mut later).is_empty());
    }

    #[test]
    fn send_web_reaches_only_the_web_clients() {
        let sockets = Sockets::default();
        let (_, mut app) = sockets.open(1, user(10), false);
        let (_, mut web) = sockets.open(2, user(10), true);

        sockets.send_web(None, "ExtensionsChanged", ());

        assert!(drain(&mut app).is_empty());
        assert_eq!(drain(&mut web).len(), 1);
    }

    #[test]
    fn send_web_to_one_user_reaches_only_that_users_web_clients() {
        let sockets = Sockets::default();
        let (_, mut mine) = sockets.open(1, user(10), true);
        let (_, mut theirs) = sockets.open(2, user(11), true);

        sockets.send_web(Some(user(10)), "ExtensionMessage", ());

        assert_eq!(drain(&mut mine).len(), 1);
        assert!(drain(&mut theirs).is_empty());
    }

    #[test]
    fn data_that_does_not_serialize_is_sent_to_nobody() {
        struct Broken;
        impl serde::Serialize for Broken {
            fn serialize<S: serde::Serializer>(&self, _serializer: S) -> Result<S::Ok, S::Error> {
                Err(<S::Error as serde::ser::Error>::custom("broken"))
            }
        }
        let sockets = Sockets::default();
        let (_, mut outbox) = sockets.open(1, user(10), false);

        assert!(!sockets.send(1, "Play", Broken));
        sockets.send_all("Play", Broken);

        assert!(drain(&mut outbox).is_empty());
    }

    #[test]
    fn messages_arrive_in_the_order_they_were_sent() {
        let sockets = Sockets::default();
        let (_, mut outbox) = sockets.open(1, user(10), false);

        sockets.send(1, "First", ());
        sockets.send(1, "Second", ());
        sockets.send(1, "Third", ());

        let kinds: Vec<Option<String>> = drain(&mut outbox).iter().map(|m| m["MessageType"].as_str().map(str::to_owned)).collect();
        assert_eq!(kinds, vec![Some("First".to_owned()), Some("Second".to_owned()), Some("Third".to_owned())]);
    }
}
