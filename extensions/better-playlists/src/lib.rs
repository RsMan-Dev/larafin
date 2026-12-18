//! Better playlists: each user's watch-later and listen-later playlists, cleared of what they have played.

mod events;
mod jellyfin;
mod lists;
mod store;

use larafin_sdk::{Event, EventKind, Extension, LogLevel, Request, Response, host};

struct BetterPlaylists;

impl Extension for BetterPlaylists {
    fn handle(request: Request) -> Response {
        let Some(user) = host::authenticated_user() else { return Response::text(401, "sign in first") };
        lists::handle(&request, &user.id)
    }

    fn on_event(event: Event) {
        if !matches!(event.kind, EventKind::UserDataSaved) || !events::played_reason(&event.data) {
            return;
        }
        let (Some(user), Some(item)) = (event.user, event.item) else { return };
        if let Err(e) = events::played(&user, &item) {
            host::log(LogLevel::Warn, &format!("better-playlists: {e}"));
        }
    }
}

larafin_sdk::export!(BetterPlaylists);
