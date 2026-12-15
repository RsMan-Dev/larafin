//! Smart playlists: each user's rules fill a playlist that follows the library by itself.

mod filter;
mod jellyfin;
mod lists;
mod plan;
mod refresh;
mod rules;
mod store;

use larafin_sdk::{Event, EventKind, Extension, LogLevel, Request, Response, host};

/// Whether the pending marks ask for every list: a scan, or the scheduled run that finds none.
fn is_global(pending: &[String]) -> bool {
    pending.is_empty() || pending.iter().any(|k| k == "pending:*")
}

/// Refreshes what the marks asked for, then clears them: every list, or only the lists of the users whose playback stopped.
fn refresh_pending() {
    let pending = host::keys("pending:");
    if is_global(&pending) {
        refresh::each(|_, _| true);
    } else {
        for key in &pending {
            let user = &key["pending:".len()..];
            refresh::each(|u, d| u == user && d.uses_played());
        }
    }
    for key in &pending {
        host::delete(key);
    }
}

struct SmartPlaylists;

impl Extension for SmartPlaylists {
    fn handle(request: Request) -> Response {
        let Some(user) = &request.user else { return Response::text(401, "sign in first") };
        lists::handle(&request, user)
    }

    fn on_event(event: Event) {
        let key = match event.kind {
            EventKind::LibraryScanned => "pending:*".to_string(),
            EventKind::PlaybackStop => match event.user {
                Some(user) => format!("pending:{user}"),
                None => return,
            },
            _ => return,
        };
        host::set(&key, b"1");
        if let Err(e) = host::start_task("refresh") {
            host::log(LogLevel::Warn, &format!("smart-playlists: {e}"));
        }
    }

    fn run_task(name: String) -> Result<(), String> {
        match name.as_str() {
            "refresh" => {
                refresh_pending();
                Ok(())
            }
            _ => Err(format!("no task `{name}`")),
        }
    }
}

larafin_sdk::export!(SmartPlaylists);

#[cfg(test)]
mod tests {
    use super::is_global;

    #[test]
    fn a_scan_or_a_scheduled_run_is_global() {
        assert!(is_global(&[]));
        assert!(is_global(&["pending:*".into(), "pending:a".into()]));
        assert!(!is_global(&["pending:a".into(), "pending:b".into()]));
    }
}
