//! The events larafin tells the extensions of: each delivered off the caller's path, in a task of its own.

use std::time::Duration;

use laravel::str::Uuid;
use serde::Serialize;

use super::{failed, within};
use crate::bindings::larafin::extension::types::{Event, EventKind};
use crate::host::Caller;

pub(crate) const EVENT_BUDGET: Duration = Duration::from_secs(10);

/// `events`: delivered off the caller's path, one task per extension.
pub fn dispatch(kind: EventKind, user: Option<Uuid>, item: Option<Uuid>, data: impl Serialize) {
    let name = event_name(kind);
    let listeners: Vec<_> = crate::extensions::with_hook("events").into_iter().filter(|e| e.manifest.events.is_empty() || e.manifest.events.iter().any(|n| n == name)).collect();
    if listeners.is_empty() {
        return;
    }
    let event = Event { kind, user: user.map(|u| u.simple().to_string()), item: item.map(|i| i.simple().to_string()), data: serde_json::to_string(&data).unwrap_or_default() };
    for extension in listeners {
        let event = event.clone();
        laravel::task::spawn(async move {
            let Some(server) = &extension.server else { return };
            let sent = async {
                let mut hooks = server.instance(Caller::default(), Some(EVENT_BUDGET)).await?;
                hooks.call_on_event(&event).await
            };
            if let Err(error) = within(EVENT_BUDGET, sent).await {
                failed(&extension, "events", format!("{error:#}"));
            }
        });
    }
}

/// The WIT name of an event, as a manifest lists it.
pub fn event_name(kind: EventKind) -> &'static str {
    match kind {
        EventKind::PlaybackStart => "playback-start",
        EventKind::PlaybackProgress => "playback-progress",
        EventKind::PlaybackStop => "playback-stop",
        EventKind::ItemAdded => "item-added",
        EventKind::ItemUpdated => "item-updated",
        EventKind::ItemRemoved => "item-removed",
        EventKind::UserCreated => "user-created",
        EventKind::UserDeleted => "user-deleted",
        EventKind::UserSignedIn => "user-signed-in",
        EventKind::LibraryScanned => "library-scanned",
        EventKind::TaskCompleted => "task-completed",
        EventKind::UserDataSaved => "user-data-saved",
    }
}
