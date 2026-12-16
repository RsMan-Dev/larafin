//! Smart playlists: each user's rules fill a playlist that follows the library by itself.

mod filter;
mod jellyfin;
mod lists;
mod plan;
mod refresh;
mod rules;
mod store;

use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::{Event, EventKind, Extension, LogLevel, Request, Response, host};

/// Seconds between two refreshes; the last one's time is kept in the cache.
const SPACING: u64 = 60;
const LAST: &str = "refresh:last";

/// Whether a refresh may start at `now`, given the last one (seconds since 1970).
fn due(last: Option<u64>, now: u64) -> bool {
    last.is_none_or(|t| now >= t + SPACING)
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Whether the pending marks ask for every list: a scan, or the scheduled run that finds none.
fn is_global(pending: &[String]) -> bool {
    pending.is_empty() || pending.iter().any(|k| k == "pending:*")
}

/// Refreshes what the marks asked for: every list, or only the lists of the users whose playback stopped. The marks read are
/// cleared first, so a mark set during the refresh asks for another one.
fn refresh_pending() {
    let pending = host::keys("pending:");
    for key in &pending {
        host::delete(key);
    }
    if is_global(&pending) {
        refresh::each(|_, _| true);
    } else {
        for key in &pending {
            let user = &key["pending:".len()..];
            refresh::each(|u, d| u == user && d.uses_played());
        }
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
        if host::keys("def:").is_empty() {
            return;
        }
        host::set(&key, b"1");
        let now = now();
        // shortcut: a mark within a minute of the last refresh waits for the next event or the six-hourly task.
        if !due(host::cache_get(LAST).and_then(|t| t.parse().ok()), now) {
            return;
        }
        host::cache_put(LAST, &now.to_string(), 3600);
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
    use super::{due, is_global};

    #[test]
    fn a_scan_or_a_scheduled_run_is_global() {
        assert!(is_global(&[]));
        assert!(is_global(&["pending:*".into(), "pending:a".into()]));
        assert!(!is_global(&["pending:a".into(), "pending:b".into()]));
    }

    #[test]
    fn a_refresh_waits_a_minute_after_the_last() {
        assert!(due(None, 5));
        assert!(!due(Some(100), 159));
        assert!(due(Some(100), 160));
    }
}
