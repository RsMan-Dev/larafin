//! Simkl: each linked user's movies and episodes watched to the end are marked as watched there.

mod history;
mod jellyfin;
mod link;
mod queue;
mod simkl;

use larafin_sdk::{Event, EventKind, Extension, LogLevel, Request, Response, host};
use simkl::Settings;

struct Simkl;

impl Extension for Simkl {
    fn handle(request: Request) -> Response {
        let settings = match larafin_sdk::settings::<Settings>() {
            Ok(s) => s,
            Err(e) => return Response::text(500, &e),
        };
        let Some(user) = request.user else { return Response::text(401, "sign in first") };
        let answer = match (request.method.as_str(), request.path.as_str()) {
            ("POST", "/link" | "/link/poll") if !settings.configured() => Ok(Response::text(503, "Simkl is not set up")),
            ("POST", "/link") => link::start(&settings, &user),
            ("POST", "/link/poll") => link::poll(&settings, &user),
            ("POST", "/unlink") => Ok(link::unlink(&user)),
            ("GET", "/status") => Ok(link::status(&user, &settings)),
            _ => Ok(Response::text(404, "not found")),
        };
        answer.unwrap_or_else(|e| Response::text(502, &e))
    }

    fn on_event(event: Event) {
        if !matches!(event.kind, EventKind::PlaybackStop) {
            return;
        }
        let (Some(user), Some(item)) = (&event.user, &event.item) else { return };
        if simkl::token(user).is_none() {
            return;
        }
        let settings = match larafin_sdk::settings::<Settings>() {
            Ok(s) if s.configured() => s,
            Ok(_) => return,
            Err(e) => return host::log(LogLevel::Warn, &format!("settings: {e}")),
        };
        let position = serde_json::from_str::<Option<u64>>(&event.data).ok().flatten().unwrap_or(0);
        if let Err(e) = history::mark(&settings, user, item, position) {
            host::log(LogLevel::Warn, &format!("mark: {e}"));
        }
    }

    fn run_task(name: String) -> Result<(), String> {
        match name.as_str() {
            "flush" => queue::run(&larafin_sdk::settings()?),
            _ => Err(format!("no task `{name}`")),
        }
    }
}

larafin_sdk::export!(Simkl);
