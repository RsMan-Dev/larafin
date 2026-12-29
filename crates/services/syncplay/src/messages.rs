//! What the groups send to their members: the shapes on the wire, and the sender the application installs.

use std::sync::OnceLock;

use laravel::str::Uuid;
use serde::Serialize;
use serde_json::value::RawValue;

/// Where the messages go: the application's sockets. Its bodies are already serialised.
pub trait Sender: Send + Sync {
    /// Sends `body` as the message `kind` to the session.
    fn send(&self, session: i64, kind: &str, body: &RawValue);
    /// Whether the session has an open socket.
    fn connected(&self, session: i64) -> bool;
}

static SENDER: OnceLock<Box<dyn Sender>> = OnceLock::new();

/// Installs the sender at start. The first one stays: `false` tells that another was installed before.
pub fn install(sender: impl Sender + 'static) -> bool {
    SENDER.set(Box::new(sender)).is_ok()
}

/// Until a sender is installed, nothing is sent and no session is connected: a server without sockets.
struct Unset;

impl Sender for Unset {
    fn send(&self, _: i64, _: &str, _: &RawValue) {}
    fn connected(&self, _: i64) -> bool {
        false
    }
}

fn sender() -> &'static dyn Sender {
    match SENDER.get() {
        Some(sender) => sender.as_ref(),
        None => &Unset,
    }
}

pub(crate) fn connected(session: i64) -> bool {
    sender().connected(session)
}

/// Sends `data` as the message `kind`. None of these messages fails to serialise, so one that did is not sent.
pub(crate) fn deliver(session: i64, kind: &str, data: impl Serialize) {
    if let Ok(body) = serde_json::value::to_raw_value(&data) {
        sender().send(session, kind, &body);
    }
}

/// The envelope of a group message: `Type` names the change, `Data` carries it.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct GroupUpdate<T: Serialize> {
    group_id: String,
    #[serde(rename = "Type")]
    kind: String,
    data: T,
}

pub(crate) fn update(session: i64, group: Uuid, kind: &str, data: impl Serialize) {
    deliver(session, "SyncPlayGroupUpdate", GroupUpdate { group_id: group.simple().to_string(), kind: kind.to_owned(), data });
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct QueueData {
    pub(crate) reason: String,
    pub(crate) last_update: String,
    pub(crate) playlist: Vec<crate::queue::Entry>,
    pub(crate) playing_item_index: i64,
    pub(crate) start_position_ticks: i64,
    pub(crate) is_playing: bool,
    pub(crate) shuffle_mode: &'static str,
    pub(crate) repeat_mode: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Command {
    pub(crate) group_id: String,
    /// The nil id with nothing playing, as Jellyfin: the apps refuse a null.
    pub(crate) playlist_item_id: String,
    pub(crate) when: String,
    pub(crate) position_ticks: i64,
    pub(crate) command: String,
    pub(crate) emitted_at: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct StateUpdate {
    pub(crate) state: &'static str,
    pub(crate) reason: String,
}
