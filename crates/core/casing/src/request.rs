//! Jellyfin clients send paths and query keys in any casing (`/users/authenticatebyname`,
//! `/videos/{id}/hls1/main/0.ts`, `?UserId=`); ASP.NET ignores case. Our routes and keys are
//! Jellyfin's, so this global layer rewrites known path segments and query keys to that casing.

use axum::extract::OriginalUri;
use http::uri::{PathAndQuery, Uri};
use http::{Method, Request};

use crate::tree::TREE;

/// The query as the client sent it, before its keys were rewritten: HLS playlists hand it back.
#[derive(Clone)]
pub struct ClientQuery(pub String);

pub fn rewrite<B>(mut request: Request<B>) -> Request<B> {
    // UPnP's own methods, which the router knows none of (`dlna::events`).
    if matches!(request.method().as_str(), "SUBSCRIBE" | "UNSUBSCRIBE") && request.uri().path().starts_with("/dlna/") {
        *request.method_mut() = Method::POST;
        return request;
    }
    if request.uri().path().ends_with(".m3u8") {
        let sent = ClientQuery(request.uri().query().unwrap_or_default().to_owned());
        request.extensions_mut().insert(sent);
    }
    let uri = request.uri();
    let legacy = legacy(request.method(), uri.path(), uri.query().unwrap_or(""));
    let (path, query) = legacy.as_ref().map_or((uri.path(), uri.query().unwrap_or("")), |(p, q)| (p.as_str(), q.as_str()));
    let Some(rewritten) = TREE.rewrite(path, query).or_else(|| legacy.as_ref().map(|(p, q)| format!("{p}?{q}"))) else { return request };
    let mut parts = uri.clone().into_parts();
    if let Ok(pq) = PathAndQuery::try_from(rewritten) {
        parts.path_and_query = Some(pq);
        if let Ok(uri) = Uri::from_parts(parts) {
            // Laravel reads the query from `OriginalUri` when the router set one.
            if let Some(original) = request.extensions_mut().get_mut::<OriginalUri>() {
                original.0 = uri.clone();
            }
            *request.uri_mut() = uri;
        }
    }
    request
}

/// Jellyfin 12 still serves, hidden from its spec, a `Users/{userId}/...` form of these routes: each
/// becomes the current route with `userId` in the query.
fn legacy(method: &Method, path: &str, query: &str) -> Option<(String, String)> {
    let rest = path.get(7..).filter(|_| path[..7].eq_ignore_ascii_case("/users/"))?;
    let mut parts = rest.trim_end_matches('/').split('/');
    let user = parts.next().filter(|u| u.len() >= 32 && u.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))?;
    let tail: Vec<&str> = parts.collect();
    let lower: Vec<String> = tail.iter().map(|s| s.to_ascii_lowercase()).collect();
    let target = match (lower.iter().map(String::as_str).collect::<Vec<_>>().as_slice(), method) {
        ([], &Method::POST) => "/users".to_owned(),
        // A user has only a Primary image.
        (["images", "primary", ..], _) => "/user_image".to_owned(),
        (["items", _, "rating"], _) => format!("/user_items/{}/rating", tail[1]),
        (["playingitems", _], _) => format!("/playing_items/{}", tail[1]),
        (["playingitems", _, "progress"], _) => format!("/playing_items/{}/progress", tail[1]),
        (["groupingoptions"], _) => "/user_views/grouping_options".to_owned(),
        (["suggestions"], _) => "/items/suggestions".to_owned(),
        (["password"], _) => "/users/password".to_owned(),
        (["configuration"], _) => "/users/configuration".to_owned(),
        _ => return None,
    };
    Some((target, if query.is_empty() { format!("userId={user}") } else { format!("userId={user}&{query}") }))
}

#[cfg(test)]
mod tests {
    use axum::extract::OriginalUri;
    use http::{Method, Request, Uri};

    use super::{ClientQuery, legacy, rewrite};

    #[test]
    fn hidden_user_routes_become_current_ones() {
        let id = "0123456789abcdef0123456789abcdef";
        let rw = |m: Method, p: &str| legacy(&m, &p.replace("@", id), "a=1").map(|(p, q)| format!("{p}?{q}"));
        assert_eq!(rw(Method::GET, "/Users/@/Images/Primary/0").as_deref(), Some(format!("/user_image?userId={id}&a=1").as_str()));
        assert_eq!(rw(Method::POST, "/users/@/PlayingItems/x/Progress").as_deref(), Some(format!("/playing_items/x/progress?userId={id}&a=1").as_str()));
        assert_eq!(rw(Method::POST, "/Users/@").as_deref(), Some(format!("/users?userId={id}&a=1").as_str()));
        assert_eq!(rw(Method::GET, "/Users/@"), None);
        assert_eq!(rw(Method::GET, "/Users/@/Items/x"), None);
        assert_eq!(rw(Method::POST, "/Users/AuthenticateByName"), None);
    }

    #[test]
    fn truncated_user_id_is_no_legacy_route() {
        assert!(legacy(&Method::POST, "/Users/0123456789abcdef", "").is_none());
    }

    #[test]
    fn user_id_with_a_non_hex_character_is_no_legacy_route() {
        assert!(legacy(&Method::POST, "/Users/0123456789abcdef0123456789abcdeg", "").is_none());
    }

    fn request(method: &str, uri: &str) -> Request<()> {
        Request::builder().method(method).uri(uri).body(()).unwrap()
    }

    #[test]
    fn request_uri_takes_the_route_casing() {
        let rewritten = rewrite(request("GET", "/useritems/resume?UserId=AbC"));
        assert_eq!(rewritten.uri().path(), "/UserItems/Resume");
        assert_eq!(rewritten.uri().query(), Some("userId=AbC"));
    }

    #[test]
    fn request_without_a_query_stays_without_one() {
        let rewritten = rewrite(request("GET", "/useritems/resume"));
        assert_eq!(rewritten.uri().to_string(), "/UserItems/Resume");
        assert_eq!(rewritten.uri().query(), None);
    }

    #[test]
    fn request_already_in_route_casing_keeps_its_uri() {
        let rewritten = rewrite(request("GET", "/UserItems/Resume?userId=1"));
        assert_eq!(rewritten.uri().to_string(), "/UserItems/Resume?userId=1");
    }

    #[test]
    fn original_uri_follows_the_rewritten_uri() {
        let mut request = request("GET", "/useritems/resume?UserId=AbC");
        request.extensions_mut().insert(OriginalUri(Uri::from_static("/useritems/resume?UserId=AbC")));
        let rewritten = rewrite(request);
        assert_eq!(rewritten.extensions().get::<OriginalUri>().map(|o| o.0.to_string()).as_deref(), Some("/UserItems/Resume?userId=AbC"));
    }

    #[test]
    fn subscribe_under_dlna_becomes_post() {
        let rewritten = rewrite(request("SUBSCRIBE", "/dlna/abc/events"));
        assert_eq!(rewritten.method(), Method::POST);
    }

    #[test]
    fn subscribe_outside_dlna_keeps_its_method() {
        let rewritten = rewrite(request("SUBSCRIBE", "/useritems/resume"));
        assert_eq!(rewritten.method().as_str(), "SUBSCRIBE");
    }

    #[test]
    fn m3u8_request_keeps_the_query_as_sent() {
        let rewritten = rewrite(request("GET", "/videos/AB12/hls1/main/0.m3u8?own_key=1&UserId=AbC"));
        assert_eq!(rewritten.extensions().get::<ClientQuery>().map(|q| q.0.as_str()), Some("own_key=1&UserId=AbC"));
    }

    #[test]
    fn other_requests_keep_no_client_query() {
        let rewritten = rewrite(request("GET", "/Items?own_key=1"));
        assert!(rewritten.extensions().get::<ClientQuery>().is_none());
    }
}
