//! The signed-in user's routes: `/extensions/smart-playlists/api/lists`.

use larafin_sdk::{Request, Response};

use crate::rules::Def;
use crate::{refresh, store};

pub fn handle(request: &Request, user: &str) -> Response {
    let path: Vec<&str> = request.path.trim_matches('/').split('/').collect();
    match (request.method.as_str(), path.as_slice()) {
        ("GET", ["lists"]) => Response::json(&store::of(user)),
        ("POST", ["lists"]) => save(request, user),
        ("DELETE", ["lists", id]) => delete(user, id),
        ("POST", ["lists", id, "refresh"]) => refresh_one(user, id),
        _ => Response::text(404, "not found"),
    }
}

/// Creates the list, or replaces it when its id is given.
fn save(request: &Request, user: &str) -> Response {
    let mut def: Def = match request.json() {
        Ok(def) => def,
        Err(e) => return Response::text(400, &e),
    };
    if let Err(e) = def.check() {
        return Response::text(400, &e);
    }
    if def.id.is_empty() {
        def.id = store::new_id();
    } else if store::get(user, &def.id).is_none() {
        return Response::text(404, "no such list");
    }
    store::save(user, &def);
    Response::json(&def)
}

fn delete(user: &str, id: &str) -> Response {
    if store::get(user, id).is_none() {
        return Response::text(404, "no such list");
    }
    store::delete(user, id);
    Response::text(204, "")
}

fn refresh_one(user: &str, id: &str) -> Response {
    let Some(def) = store::get(user, id) else { return Response::text(404, "no such list") };
    match refresh::one(user, &def) {
        Ok(outcome) => Response::json(&outcome),
        Err(e) => Response::text(502, &e),
    }
}
