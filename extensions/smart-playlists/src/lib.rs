//! Smart playlists: each user's rules fill a playlist that follows the library by itself.

mod filter;
mod jellyfin;
mod lists;
mod plan;
mod refresh;
mod rules;
mod store;

use larafin_sdk::{Event, EventKind, Extension, Request, Response};

struct SmartPlaylists;

impl Extension for SmartPlaylists {
    fn handle(request: Request) -> Response {
        let Some(user) = &request.user else { return Response::text(401, "sign in first") };
        lists::handle(&request, user)
    }

    fn on_event(event: Event) {
        match event.kind {
            EventKind::LibraryScanned => refresh::each(|_, _| true),
            EventKind::PlaybackStop => {
                if let Some(user) = event.user {
                    refresh::each(|u, d| u == user && d.uses_played());
                }
            }
            _ => {}
        }
    }

    fn run_task(name: String) -> Result<(), String> {
        match name.as_str() {
            "refresh" => {
                refresh::each(|_, _| true);
                Ok(())
            }
            _ => Err(format!("no task `{name}`")),
        }
    }
}

larafin_sdk::export!(SmartPlaylists);
