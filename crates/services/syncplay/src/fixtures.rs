//! Test helpers: a sender that records what it is sent, and a group built by hand. Each test makes its own recorder, so nothing is shared between tests.

use std::sync::{Arc, Mutex, PoisonError};

use serde_json::Value;
use serde_json::value::RawValue;

use crate::group::Group;
use crate::messages::Sender;

/// Records every message sent, with its session: the envelope kind and the parsed body. Its sessions are the open sockets.
pub(crate) struct Recorder {
    sent: Mutex<Vec<(i64, String, Value)>>,
    open: Vec<i64>,
}

impl Recorder {
    pub(crate) fn new(open: &[i64]) -> Arc<Self> {
        Arc::new(Self { sent: Mutex::new(Vec::new()), open: open.to_vec() })
    }

    /// What was sent to the session, in order: the envelope kind and the body.
    pub(crate) fn sent(&self, session: i64) -> Vec<(String, Value)> {
        self.sent.lock().unwrap_or_else(PoisonError::into_inner).iter().filter(|(s, _, _)| *s == session).map(|(_, kind, body)| (kind.clone(), body.clone())).collect()
    }

    /// The types of the messages the session got, in order: `Type` of a group update, `Command` of a command.
    pub(crate) fn types(&self, session: i64) -> Vec<String> {
        self.sent(session).into_iter().map(|(kind, body)| {
            let key = if kind == "SyncPlayCommand" { "Command" } else { "Type" };
            body[key].as_str().unwrap_or_default().to_owned()
        }).collect()
    }
}

impl Sender for Recorder {
    fn send(&self, session: i64, kind: &str, body: &RawValue) {
        let value = serde_json::from_str(body.get()).unwrap_or_default();
        self.sent.lock().unwrap_or_else(PoisonError::into_inner).push((session, kind.to_owned(), value));
    }

    fn connected(&self, session: i64) -> bool {
        self.open.contains(&session)
    }
}

/// A group in the given state and repeat mode, playing `index`, with the queue ["a", "b"] (playlist ids "pa", "pb").
pub(crate) fn group(state: &'static str, repeat: &str, index: Option<usize>, sender: Arc<dyn Sender>) -> Group {
    Group {
        id: laravel::str::Uuid::nil(), sender, name: String::new(), state, members: Default::default(), ready: Default::default(), ignore_wait: Default::default(), pings: Default::default(), jumped: false,
        playlist: ["a", "b"].map(|i| crate::queue::Entry { item_id: i.into(), playlist_item_id: format!("p{i}") }).to_vec(), sorted: None, index, position: 0, since: 0,
        resume: false, shuffle: "Sorted", repeat: repeat.into(), updated: 0,
    }
}

/// The application the tests run in: `laravel::now()`, and so the clock of the groups, only works inside one.
pub(crate) fn create() -> laravel::Application {
    laravel::Application::configure()
        .with_providers(|providers| {
            providers.add(crate::SyncPlayServiceProvider);
        })
        .create()
}

/// An application where the sockets' contract is registered: a recorder stands in for them.
pub(crate) fn with_sender() -> laravel::Application {
    laravel::Application::configure()
        .with_providers(|providers| {
            providers.add(crate::SyncPlayServiceProvider);
        })
        .with_services(|app| {
            app.instance_as::<dyn Sender>(Recorder::new(&[]));
        })
        .create()
}
