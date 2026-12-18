//! The signed-in user's routes: `/extensions/better-playlists/api/lists`.

use larafin_sdk::{Request, Response, t};
use serde_json::{Map, json};

use crate::jellyfin;
use crate::store::{self, KINDS, Kind};

pub fn handle(request: &Request, user: &str) -> Response {
    let path = request.path.trim_matches('/');
    match (request.method.as_str(), path) {
        ("GET", "lists") => get(user),
        ("POST", path) => match path.strip_prefix("lists/").and_then(|rest| rest.strip_suffix("/items")) {
            Some(kind) => match Kind::parse(kind) {
                Some(kind) => add(request, user, kind),
                None => Response::text(400, "no such list"),
            },
            None => Response::text(404, "not found"),
        },
        _ => Response::text(404, "not found"),
    }
}

/// Each list's id, or null; an id whose playlist is gone is forgotten.
fn get(user: &str) -> Response {
    let mut body = Map::new();
    for kind in KINDS {
        let id = match store::get(user, kind) {
            Some(id) => match jellyfin::playlist(user, &id) {
                Ok(Some(_)) => Some(id),
                Ok(None) => {
                    store::forget(user, kind);
                    None
                }
                Err(e) => return Response::text(502, &e),
            },
            None => adopt(user, kind),
        };
        body.insert(kind.name().into(), json!(id));
    }
    Response::json(&body)
}

/// Adds the `ids` to the list, which is made first when it is missing.
fn add(request: &Request, user: &str, kind: Kind) -> Response {
    let Some(items) = request.param("ids").and_then(|csv| ids(&csv)) else { return Response::text(400, "bad ids") };
    let list = ensure(user, kind).and_then(|(id, name)| jellyfin::add(user, &id, &items).map(|_| (id, name)));
    match list {
        Ok((id, name)) => Response::json(&json!({ "id": id, "name": name })),
        Err(e) => Response::text(500, &e),
    }
}

/// The watch-later playlist the core kept, else a playlist of the user's named as the list: stored as the user's list.
fn adopt(user: &str, kind: Kind) -> Option<String> {
    let legacy = matches!(kind, Kind::Watch).then(|| jellyfin::legacy(user)).flatten();
    let id = legacy.or_else(|| jellyfin::named(user, &t(kind.title(), &[])))?;
    jellyfin::playlist(user, &id).ok().flatten()?;
    store::set(user, kind, &id);
    Some(id)
}

/// The list's id and name: the stored playlist, else the core's old one, else a new one, which is stored.
fn ensure(user: &str, kind: Kind) -> Result<(String, String), String> {
    if let Some(id) = store::get(user, kind) {
        match jellyfin::playlist(user, &id)? {
            Some(playlist) => return Ok((id, playlist.name)),
            None => store::forget(user, kind),
        }
    }
    if let Some(id) = adopt(user, kind) {
        if let Some(playlist) = jellyfin::playlist(user, &id)? {
            return Ok((id, playlist.name));
        }
    }
    let name = t(kind.title(), &[]);
    let id = jellyfin::create(user, kind, &name)?;
    store::set(user, kind, &id);
    Ok((id, name))
}

/// The comma-separated item ids, each checked; none when one is not an id.
fn ids(csv: &str) -> Option<Vec<String>> {
    let ids: Vec<String> = csv.split(',').map(str::to_owned).collect();
    ids.iter().all(|id| jellyfin::is_id(id)).then_some(ids)
}

#[cfg(test)]
mod tests {
    use super::ids;

    #[test]
    fn item_ids_are_a_list_of_ids() {
        let a = "0123456789abcdef0123456789abcdef";
        let b = "fedcba9876543210fedcba9876543210";
        assert_eq!(ids(&format!("{a},{b}")), Some(vec![a.to_owned(), b.to_owned()]));
        assert_eq!(ids(""), None);
        assert_eq!(ids(&format!("{a},x")), None);
    }
}
