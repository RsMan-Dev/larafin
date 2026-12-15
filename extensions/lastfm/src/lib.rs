//! Last.fm: each linked user's music is announced and scrobbled, and the tracks they loved there become favourites.

mod api;
mod jellyfin;
mod link;
mod loved;
mod md5;
mod queue;
mod scrobble;

use larafin_sdk::{Event, EventKind, Extension, LogLevel, Request, Response, host};

struct Lastfm;

impl Extension for Lastfm {
    fn handle(request: Request) -> Response {
        let settings = match larafin_sdk::settings::<api::Settings>() {
            Ok(s) => s,
            Err(e) => return Response::text(500, &e),
        };
        if !settings.configured() {
            return Response::text(503, "Last.fm is not set up");
        }
        let Some(user) = request.user.clone() else { return Response::text(401, "sign in first") };
        let answer = match (request.method.as_str(), request.path.as_str()) {
            ("POST", "/link") => link::start(&settings, &user, &request),
            ("POST", "/callback") => match request.json() {
                Ok(answer) => Ok(link::callback(&settings, &user, answer)),
                Err(_) => Ok(Response::text(400, "bad callback")),
            },
            ("GET", "/callback") => Ok(Response::text(405, "post the callback")),
            ("POST", "/unlink") => Ok(link::unlink(&user)),
            ("GET", "/status") => Ok(link::status(&user)),
            ("POST", "/options") => match request.json() {
                Ok(options) => Ok(link::options(&user, options)),
                Err(_) => Ok(Response::text(400, "bad options")),
            },
            _ => Ok(Response::text(404, "not found")),
        };
        answer.unwrap_or_else(|e| Response::text(502, &e))
    }

    fn on_event(event: Event) {
        let (Some(user), Some(item)) = (&event.user, &event.item) else { return };
        if !matches!(event.kind, EventKind::PlaybackStart | EventKind::PlaybackStop) {
            return;
        }
        let settings = match larafin_sdk::settings::<api::Settings>() {
            Ok(s) if s.configured() => s,
            Ok(_) => return,
            Err(e) => return host::log(LogLevel::Warn, &format!("settings: {e}")),
        };
        let Some(link) = link::link(user) else { return };
        let position = serde_json::from_str::<Option<u64>>(&event.data).ok().flatten().unwrap_or(0);
        let sent = match event.kind {
            EventKind::PlaybackStop => scrobble::stopped(&settings, &link, user, item, position),
            _ => scrobble::started(&settings, &link, user, item),
        };
        if let Err(e) = sent {
            host::log(LogLevel::Warn, &format!("scrobble: {e}"));
        }
    }

    fn run_task(name: String) -> Result<(), String> {
        let settings = larafin_sdk::settings::<api::Settings>()?;
        if !settings.configured() {
            return Err("Last.fm is not set up".into());
        }
        match name.as_str() {
            "flush" => queue::run(&settings),
            "loved" => loved::run(&settings),
            _ => Err(format!("no task `{name}`")),
        }
    }
}

larafin_sdk::export!(Lastfm);
