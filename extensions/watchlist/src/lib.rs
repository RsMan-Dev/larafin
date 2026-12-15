//! Watchlist: each user's movies and series to watch later, apart from the favorites; a movie or episode watched to the end can leave it.

mod jellyfin;
mod list;
mod store;
mod watch;

use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::{Event, EventKind, Extension, LogLevel, Request, Response, host};
use serde::Deserialize;
use serde_json::json;

const KINDS: [&str; 4] = ["Movie", "Series", "Season", "Episode"];

struct Watchlist;

#[derive(Deserialize)]
struct Ids {
    ids: Vec<String>,
}

impl Extension for Watchlist {
    fn handle(request: Request) -> Response {
        let Some(user) = request.user.clone() else { return Response::text(401, "sign in first") };
        store::migrate(&user).and_then(|_| answer(&request, &user)).unwrap_or_else(|e| Response::text(500, &e))
    }

    fn on_event(event: Event) {
        if !matches!(event.kind, EventKind::PlaybackStop) {
            return;
        }
        let (Some(user), Some(item)) = (&event.user, &event.item) else { return };
        let position = serde_json::from_str::<Option<u64>>(&event.data).ok().flatten().unwrap_or(0);
        if let Err(e) = watch::finished(user, item, position) {
            host::log(LogLevel::Warn, &format!("watchlist: {e}"));
        }
    }
}

fn answer(request: &Request, user: &str) -> Result<Response, String> {
    let (method, path) = (request.method.as_str(), request.path.as_str());
    let id = path.rsplit('/').next().unwrap_or_default();
    Ok(match (method, path) {
        ("GET", "/list") => Response::json(&store::load(user)?),
        ("GET", p) if p.starts_with("/has/") => {
            let found = store::get(user, id)?.is_some();
            Response::json(&json!({ "in": found }))
        }
        ("PUT", _) if path.starts_with("/list/") => return put(user, id),
        ("DELETE", _) if path.starts_with("/list/") => {
            store::remove(user, id);
            no_content()
        }
        ("POST", "/remove") => return remove_many(request, user),
        ("GET", "/options") => Response::json(&store::options(user)?),
        ("PUT", "/options") => match request.json::<store::Options>() {
            Ok(options) => {
                store::save_options(user, &options)?;
                no_content()
            }
            Err(e) => Response::text(400, &e),
        },
        _ => Response::text(404, "not found"),
    })
}

/// Adds a title the user can see, when it is a movie, a series, a season or an episode.
fn put(user: &str, id: &str) -> Result<Response, String> {
    if !is_id(id) {
        return Ok(Response::text(400, "not an id"));
    }
    let Ok(found) = jellyfin::item(id) else { return Ok(Response::text(404, "no such title for you")) };
    if !KINDS.contains(&found.kind.as_str()) {
        return Ok(Response::text(400, "only movies, series, seasons and episodes"));
    }
    if store::get(user, id)?.is_none() {
        if !list::room(store::count(user)) {
            return Ok(Response::text(409, "the list is full"));
        }
        store::put(user, &list::Entry { id: id.into(), added: now() })?;
    }
    Ok(no_content())
}

/// Removes several titles at once, as the library drops the ones it no longer has.
fn remove_many(request: &Request, user: &str) -> Result<Response, String> {
    let Ok(body) = request.json::<Ids>() else { return Ok(Response::text(400, "ids")) };
    if !body.ids.iter().all(|id| is_id(id)) {
        return Ok(Response::text(400, "not an id"));
    }
    for id in &body.ids {
        store::remove(user, id);
    }
    Ok(no_content())
}

fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

fn no_content() -> Response {
    Response::text(204, "")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

larafin_sdk::export!(Watchlist);
