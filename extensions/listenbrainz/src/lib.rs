//! ListenBrainz: each linked user's music is announced as now playing and listened to, and what fails waits in a queue.

mod api;
mod jellyfin;
mod link;
mod listen;
mod queue;

use larafin_sdk::{Event, EventKind, Extension, Request, Response};
use serde_json::json;

struct ListenBrainz;

impl Extension for ListenBrainz {
    fn handle(request: Request) -> Response {
        let Some(user) = request.user.clone() else { return Response::text(401, "sign in first") };
        match (request.method.as_str(), request.path.as_str()) {
            ("POST", "/link") => match request.json() {
                Ok(answer) => link::start(&user, answer),
                Err(_) => Response::text(400, "bad token"),
            },
            ("POST", "/unlink") => {
                link::forget(&user);
                Response::json(&json!({ "linked": false }))
            }
            ("GET", "/status") => link::status(&user),
            _ => Response::text(404, "not found"),
        }
    }

    fn on_event(event: Event) {
        let (Some(user), Some(item)) = (&event.user, &event.item) else { return };
        if !matches!(event.kind, EventKind::PlaybackStart | EventKind::PlaybackStop) {
            return;
        }
        let Some(link) = link::link(user) else { return };
        let position = serde_json::from_str::<Option<u64>>(&event.data).ok().flatten().unwrap_or(0);
        let sent = match event.kind {
            EventKind::PlaybackStop => listen::stopped(&link, user, item, position),
            _ => listen::started(&link, user, item),
        };
        if let Err(e) = sent {
            link::failed(user, "listen", e);
        }
    }

    fn run_task(name: String) -> Result<(), String> {
        match name.as_str() {
            "flush" => queue::run(),
            _ => Err(format!("no task `{name}`")),
        }
    }
}

larafin_sdk::export!(ListenBrainz);
