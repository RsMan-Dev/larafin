//! The sessions hear of a timer booked or cancelled: RecordingNotifier.cs.

use laravel::container::Inject;
use laravel::event::{Event, listener};
use laravel::str::Uuid;
use serde::Serialize;

use larafin_db::{TimerChanged, User, policy};
use larafin_sockets::Sockets;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct TimerEvent {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    program_id: Option<String>,
}

/// Runs inside the dispatch, as the timer's write does, so a failed read stops the write as before.
#[listener(at_dispatch)]
pub(crate) async fn notify_timer_sessions(event: Event<TimerChanged>, sockets: Inject<Sockets>) -> laravel::Result<()> {
    notify(&sockets, &event.kind, event.id, event.program_id).await
}

pub(crate) async fn notify(sockets: &Sockets, kind: &str, id: Uuid, program_id: Option<Uuid>) -> laravel::Result<()> {
    let program_id = program_id.map(|p| p.simple().to_string());
    for user in User::query().get().await?.iter().filter(|u| policy(u).enable_live_tv_access) {
        sockets.send_to_user(user.id, kind, TimerEvent { id: id.simple().to_string(), program_id: program_id.clone() });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::TimerEvent;

    #[test]
    fn a_timer_event_without_programme_omits_it() {
        let event = TimerEvent { id: "a".to_owned(), program_id: None };
        assert_eq!(serde_json::to_string(&event).unwrap(), r#"{"Id":"a"}"#);
    }

    #[test]
    fn a_timer_event_names_its_programme_in_pascal_case() {
        let event = TimerEvent { id: "a".to_owned(), program_id: Some("b".to_owned()) };
        assert_eq!(serde_json::to_string(&event).unwrap(), r#"{"Id":"a","ProgramId":"b"}"#);
    }
}
