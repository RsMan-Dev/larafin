//! Watchlist: each user's movies and series to watch later, apart from the favorites, in "Ma liste" and in named lists; a movie or episode watched to the end can leave them.

mod jellyfin;
mod list;
mod store;
mod watch;

use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::{Event, EventKind, Extension, LogLevel, Request, Response, host};
use serde::Deserialize;
use serde_json::json;

use store::{DEFAULT, List};

const KINDS: [&str; 4] = ["Movie", "Series", "Season", "Episode"];

struct Watchlist;

#[derive(Deserialize)]
struct Ids {
    ids: Vec<String>,
}

#[derive(Deserialize)]
struct Name {
    name: String,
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
    let path: Vec<&str> = request.path.trim_start_matches('/').split('/').collect();
    if let ["lists", list, ..] = path.as_slice() {
        if *list != DEFAULT && !store::lists(user)?.iter().any(|l| l.id == *list) {
            return Ok(Response::text(404, "no such list"));
        }
    }
    Ok(match (request.method.as_str(), path.as_slice()) {
        ("GET", ["list"]) => Response::json(&store::load(user, DEFAULT)?),
        ("GET", ["has", id]) => Response::json(&json!({ "in": store::get(user, DEFAULT, id)?.is_some() })),
        ("PUT", ["list", id]) => return put(user, DEFAULT, id),
        ("DELETE", ["list", id]) => {
            store::remove(user, DEFAULT, id);
            no_content()
        }
        ("POST", ["remove"]) => return remove_many(request, user),
        ("GET", ["options"]) => Response::json(&store::options(user)?),
        ("PUT", ["options"]) => match request.json::<store::Options>() {
            Ok(options) => {
                store::save_options(user, &options)?;
                no_content()
            }
            Err(e) => Response::text(400, &e),
        },
        ("GET", ["lists"]) => return overview(user),
        ("POST", ["lists"]) => return create(request, user),
        ("PATCH", ["lists", list]) if *list != DEFAULT => return rename(request, user, list),
        ("DELETE", ["lists", list]) if *list != DEFAULT => return delete_list(user, list),
        ("PATCH" | "DELETE", ["lists", _]) => Response::text(403, "the default list has no name and stays"),
        ("GET", ["lists", list]) => Response::json(&store::load(user, list)?),
        ("PUT", ["lists", list, id]) => return put(user, list, id),
        ("DELETE", ["lists", list, id]) => {
            store::remove(user, list, id);
            no_content()
        }
        ("GET", ["item", id]) => Response::json(&store::lists_of(user, id)?),
        _ => Response::text(404, "not found"),
    })
}

/// The lists with their counts, the default one first.
fn overview(user: &str) -> Result<Response, String> {
    let mut all = vec![json!({ "id": DEFAULT, "name": DEFAULT, "count": store::count(user, DEFAULT) })];
    for list in store::lists(user)? {
        all.push(json!({ "id": list.id, "name": list.name, "count": store::count(user, &list.id) }));
    }
    Ok(Response::json(&all))
}

fn create(request: &Request, user: &str) -> Result<Response, String> {
    let Some(name) = name_of(request) else { return Ok(Response::text(422, "a name of 1 to 80 characters")) };
    let mut lists = store::lists(user)?;
    if lists.len() >= store::MAX_LISTS {
        return Ok(Response::text(409, "too many lists"));
    }
    let millis = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let list = List { id: list::new_id(millis), name };
    lists.push(list.clone());
    store::save_lists(user, &lists)?;
    Ok(Response::json(&list))
}

fn rename(request: &Request, user: &str, id: &str) -> Result<Response, String> {
    let Some(name) = name_of(request) else { return Ok(Response::text(422, "a name of 1 to 80 characters")) };
    let mut lists = store::lists(user)?;
    if let Some(list) = lists.iter_mut().find(|l| l.id == id) {
        list.name = name;
    }
    store::save_lists(user, &lists)?;
    Ok(no_content())
}

fn delete_list(user: &str, id: &str) -> Result<Response, String> {
    let kept: Vec<List> = store::lists(user)?.into_iter().filter(|l| l.id != id).collect();
    store::save_lists(user, &kept)?;
    store::clear(user, id);
    Ok(no_content())
}

/// Adds a title the user can see, when it is a movie, a series, a season or an episode.
fn put(user: &str, list: &str, id: &str) -> Result<Response, String> {
    if !is_id(id) {
        return Ok(Response::text(400, "not an id"));
    }
    let Ok(found) = jellyfin::item(id) else { return Ok(Response::text(404, "no such title for you")) };
    if !KINDS.contains(&found.kind.as_str()) {
        return Ok(Response::text(400, "only movies, series, seasons and episodes"));
    }
    if store::get(user, list, id)?.is_none() {
        if !list::room(store::count(user, list)) {
            return Ok(Response::text(409, "the list is full"));
        }
        store::put(user, list, &list::Entry { id: id.into(), added: now() })?;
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
        store::remove(user, DEFAULT, id);
    }
    Ok(no_content())
}

/// The name in the body, when it is valid.
fn name_of(request: &Request) -> Option<String> {
    clean_name(&request.json::<Name>().ok()?.name)
}

/// The name trimmed: one to 80 characters, none otherwise.
fn clean_name(name: &str) -> Option<String> {
    let name = name.trim();
    (!name.is_empty() && name.chars().count() <= 80).then(|| name.to_string())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_trimmed_and_one_to_eighty_characters() {
        assert_eq!(clean_name("  Films  "), Some("Films".to_string()));
        assert_eq!(clean_name("   "), None);
        assert!(clean_name(&"é".repeat(80)).is_some());
        assert!(clean_name(&"é".repeat(81)).is_none());
    }
}
