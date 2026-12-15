//! Personal ratings: each user's stars, from half a star to five, on a movie, series, episode or album, and the average of the server.

mod jellyfin;
mod ratings;
mod store;

use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::{Extension, Request, Response};
use serde::Deserialize;
use serde_json::json;

const KINDS: [&str; 4] = ["Movie", "Series", "Episode", "MusicAlbum"];

struct UserRatings;

#[derive(Deserialize)]
struct Body {
    stars: u64,
}

impl Extension for UserRatings {
    fn handle(request: Request) -> Response {
        let Some(user) = request.user.clone() else { return Response::text(401, "sign in first") };
        answer(&request, &user).unwrap_or_else(|e| Response::text(500, &e))
    }
}

fn answer(request: &Request, user: &str) -> Result<Response, String> {
    let path = request.path.as_str();
    let Some(id) = path.strip_prefix("/item/") else {
        return Ok(match (request.method.as_str(), path) {
            ("GET", "/mine") => Response::json(&ratings::mine(&store::notes(user)?)),
            _ => Response::text(404, "not found"),
        });
    };
    if !ratings::is_id(id) {
        return Ok(Response::text(400, "not an id"));
    }
    Ok(match request.method.as_str() {
        "GET" => {
            let mine = store::notes(user)?.get(id).map(|n| n.stars);
            let total = store::total(id)?;
            Response::json(&json!({ "mine": mine, "average": ratings::average(&total), "count": total.count }))
        }
        "PUT" => return put(request, user, id),
        "DELETE" => {
            let (mut notes, mut total) = (store::notes(user)?, store::total(id)?);
            if ratings::remove(&mut notes, &mut total, id) {
                store::save_notes(user, &notes)?;
                store::save_total(id, &total)?;
            }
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
    let (mut notes, mut total) = (store::notes(user)?, store::total(id)?);
    if let Err(e) = ratings::set(&mut notes, &mut total, id, stars, now()) {
        return Ok(Response::text(409, e));
    }
    store::save_notes(user, &notes)?;
    store::save_total(id, &total)?;
    Ok(no_content())
}

fn no_content() -> Response {
    Response::text(204, "")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

larafin_sdk::export!(UserRatings);
