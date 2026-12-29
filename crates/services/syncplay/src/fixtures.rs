//! Test helpers: a recording sender in place of the sockets, and a group built by hand. Each test uses its own session ids, since the tests share the sender.

use std::sync::{Mutex, Once, PoisonError};

use serde_json::Value;
use serde_json::value::RawValue;

use crate::group::Group;
use crate::messages::{Sender, install};

/// Every message sent, with its session: the envelope kind and the parsed body.
static SENT: Mutex<Vec<(i64, String, Value)>> = Mutex::new(Vec::new());
/// The sessions that have an open socket in the tests.
static CONNECTED: Mutex<Vec<i64>> = Mutex::new(Vec::new());

struct Recorder;

impl Sender for Recorder {
    fn send(&self, session: i64, kind: &str, body: &RawValue) {
        let value = serde_json::from_str(body.get()).unwrap_or_default();
        SENT.lock().unwrap_or_else(PoisonError::into_inner).push((session, kind.to_owned(), value));
    }

    fn connected(&self, session: i64) -> bool {
        CONNECTED.lock().unwrap_or_else(PoisonError::into_inner).contains(&session)
    }
}

/// Installs the recorder once for the whole test binary.
pub(crate) fn setup() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        install(Recorder);
    });
}

/// Marks the session as having an open socket.
pub(crate) fn connect(session: i64) {
    CONNECTED.lock().unwrap_or_else(PoisonError::into_inner).push(session);
}

/// What was sent to the session, in order: the envelope kind and the body.
pub(crate) fn sent(session: i64) -> Vec<(String, Value)> {
    SENT.lock().unwrap_or_else(PoisonError::into_inner).iter().filter(|(s, _, _)| *s == session).map(|(_, kind, body)| (kind.clone(), body.clone())).collect()
}

/// The types of the messages the session got, in order: `Type` of a group update, `Command` of a command.
pub(crate) fn types(session: i64) -> Vec<String> {
    sent(session).into_iter().map(|(kind, body)| {
        let key = if kind == "SyncPlayCommand" { "Command" } else { "Type" };
        body[key].as_str().unwrap_or_default().to_owned()
    }).collect()
}

/// A group in the given state and repeat mode, playing `index`, with the queue ["a", "b"] (playlist ids "pa", "pb").
pub(crate) fn group(state: &'static str, repeat: &str, index: Option<usize>) -> Group {
    Group {
        id: laravel::str::Uuid::nil(), name: String::new(), state, members: Default::default(), ready: Default::default(), ignore_wait: Default::default(), pings: Default::default(), jumped: false,
        playlist: ["a", "b"].map(|i| crate::queue::Entry { item_id: i.into(), playlist_item_id: format!("p{i}") }).to_vec(), sorted: None, index, position: 0, since: 0,
        resume: false, shuffle: "Sorted", repeat: repeat.into(), updated: 0,
    }
}

/// The application the tests run in: `laravel::now()`, and so the clock of the groups, only works inside one.
pub(crate) fn create() -> laravel::Application {
    laravel::Application::configure().create()
}
