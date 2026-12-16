//! Trakt: each linked user's playback is scrobbled live, and what they watched on Trakt is marked as played here.

mod jellyfin;
mod link;
mod queue;
mod scrobble;
mod sync;
mod trakt;

use larafin_sdk::{Event, EventKind, Extension, LogLevel, Request, Response, host};
use trakt::Settings;

struct Trakt;

impl Extension for Trakt {
    fn handle(request: Request) -> Response {
        let settings = match larafin_sdk::settings::<Settings>() {
            Ok(s) => s,
            Err(e) => return Response::text(500, &e),
        };
        let Some(user) = request.user else { return Response::text(401, "sign in first") };
        let answer = match (request.method.as_str(), request.path.as_str()) {
            ("POST", "/link" | "/link/poll") if !settings.configured() => Ok(Response::text(503, "Trakt is not set up")),
            ("POST", "/link") => link::start(&settings, &user),
            ("POST", "/link/poll") => link::poll(&settings, &user),
            ("POST", "/unlink") => Ok(link::unlink(&settings, &user)),
            ("GET", "/status") => Ok(link::status(&user, &settings)),
            _ => Ok(Response::text(404, "not found")),
        };
        answer.unwrap_or_else(|e| Response::text(502, &e))
    }

    fn on_event(event: Event) {
        let action = match event.kind {
            EventKind::PlaybackStart => "start",
            EventKind::PlaybackStop => "stop",
            _ => return,
        };
        let (Some(user), Some(item)) = (&event.user, &event.item) else { return };
        if trakt::tokens(user).is_none() {
            return;
        }
        let settings = match larafin_sdk::settings::<Settings>() {
            Ok(s) if s.configured() => s,
            Ok(_) => return,
            Err(e) => return host::log(LogLevel::Warn, &format!("settings: {e}")),
        };
        let position = serde_json::from_str::<Option<u64>>(&event.data).ok().flatten().unwrap_or(0);
        if let Err(e) = scrobble::scrobble(&settings, action, user, item, position) {
            host::log(LogLevel::Warn, &format!("scrobble {action}: {e}"));
        }
    }

    fn run_task(name: String) -> Result<(), String> {
        match name.as_str() {
            "sync" => sync::run(&larafin_sdk::settings()?),
            "flush" => queue::run(&larafin_sdk::settings()?),
            _ => Err(format!("no task `{name}`")),
        }
    }
}

larafin_sdk::export!(Trakt);
