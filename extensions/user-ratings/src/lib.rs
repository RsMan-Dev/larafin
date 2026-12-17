//! Personal ratings: each user's stars, from half a star to five, on a movie, series, episode or album, and the average of the server.

mod jellyfin;
mod ratings;
mod store;

use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::{Extension, LogLevel, Request, Response, host};
use serde::Deserialize;
use serde_json::json;

const KINDS: [&str; 4] = ["Movie", "Series", "Episode", "MusicAlbum"];

struct UserRatings;

#[derive(Deserialize)]
struct Body {
    stars: u64,
}

#[derive(Deserialize)]
struct Ids {
    ids: Vec<String>,
}

impl Extension for UserRatings {
    fn handle(request: Request) -> Response {
        let Some(user) = request.user.clone() else { return Response::text(401, "sign in first") };
        store::migrate(&user).and_then(|_| answer(&request, &user)).unwrap_or_else(|e| Response::text(500, &e))
    }
}

fn answer(request: &Request, user: &str) -> Result<Response, String> {
    let path = request.path.as_str();
    let Some(id) = path.strip_prefix("/item/") else {
        return Ok(match (request.method.as_str(), path) {
            ("GET", "/mine") => Response::json(&ratings::mine(&store::notes(user)?)),
            ("POST", "/remove") => return remove_many(request, user),
            _ => Response::text(404, "not found"),
        });
    };
    if !ratings::is_id(id) {
        return Ok(Response::text(400, "not an id"));
    }
    Ok(match request.method.as_str() {
        "GET" => {
            let mine = store::note(user, id)?.map(|n| n.stars);
            let total = store::total(id)?;
            Response::json(&json!({ "mine": mine, "average": ratings::average(&total), "count": total.count }))
        }
        "PUT" => return put(request, user, id),
        "DELETE" => {
            remove(user, id)?;
            no_content()
        }
        _ => Response::text(404, "not found"),
    })
}

/// Rates a title the user can see, when it is of a rated kind.
fn put(request: &Request, user: &str, id: &str) -> Result<Response, String> {
    let stars = match request.json::<Body>() {
        Ok(body) if ratings::valid(body.stars) => body.stars as u8,
        _ => return Ok(Response::text(400, "stars from 1 to 10")),
    };
    let Ok(found) = jellyfin::item(id) else { return Ok(Response::text(404, "no such title for you")) };
    if !KINDS.contains(&found.kind.as_str()) {
        return Ok(Response::text(404, "only movies, series, episodes and albums can be rated"));
    }
    let old = store::note(user, id)?;
    if old.is_none() && !ratings::room(store::count(user)) {
        return Ok(Response::text(409, "the ratings are full"));
    }
    store::change_total(id, |total| ratings::set(total, old, stars))?;
    store::save_note(user, id, &ratings::Note { stars, at: now() })?;
    mirror(id, Some(stars));
    Ok(no_content())
}

/// Removes the notes of several titles at once, as the library drops the ones it no longer has.
fn remove_many(request: &Request, user: &str) -> Result<Response, String> {
    let Ok(body) = request.json::<Ids>() else { return Ok(Response::text(400, "ids")) };
    if !body.ids.iter().all(|id| ratings::is_id(id)) {
        return Ok(Response::text(400, "not an id"));
    }
    for id in &body.ids {
        remove(user, id)?;
    }
    Ok(no_content())
}

/// Drops the note of `id` and its share of the total; nothing is written when there is no note.
fn remove(user: &str, id: &str) -> Result<(), String> {
    let Some(old) = store::note(user, id)? else { return Ok(()) };
    store::change_total(id, |total| ratings::unlink(total, old.stars))?;
    store::delete_note(user, id);
    mirror(id, None);
    Ok(())
}

/// Copies the note into the item's Jellyfin data; a failure is logged and the note stands.
fn mirror(id: &str, stars: Option<u8>) {
    if let Err(e) = jellyfin::set_rating(id, stars) {
        host::log(LogLevel::Warn, &format!("rating of {id} not written to Jellyfin: {e}"));
    }
}

fn no_content() -> Response {
    Response::text(204, "")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

larafin_sdk::export!(UserRatings);
