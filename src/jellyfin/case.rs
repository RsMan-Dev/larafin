//! Jellyfin clients send paths and query keys in any casing (`/users/authenticatebyname`,
//! `/videos/{id}/hls1/main/0.ts`, `?UserId=`); ASP.NET ignores case. Our routes and keys are
//! Jellyfin's, so this global layer rewrites known path segments and query keys to that casing.

use std::collections::HashMap;
use std::sync::LazyLock;

use http::{Method, Request};
use laravel::axum::extract::OriginalUri;
use http::uri::{PathAndQuery, Uri};

static TREE: LazyLock<Tree> = LazyLock::new(|| Tree::new(include_str!("../../resources/jellyfin/routes.txt")));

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

#[derive(Default)]
struct Node {
    fixed: HashMap<String, (String, usize)>,
    param: Option<usize>,
    /// A template ends here: a path that stops elsewhere (`/libraries/x.js`) is no route and keeps its casing.
    end: bool,
}

struct Tree {
    nodes: Vec<Node>,
    keys: HashMap<String, String>,
}

impl Tree {
    fn new(templates: &str) -> Self {
        let mut tree = Tree { nodes: vec![Node::default()], keys: HashMap::new() };
        for line in templates.lines().filter(|l| !l.starts_with('#')) {
            if let Some(key) = line.strip_prefix('?') {
                // Auth keys stay as sent: `ApiKey` and the legacy `api_key` must stay told apart.
                if canon(key) != "apikey" {
                    tree.keys.insert(canon(key), key.to_owned());
                }
                continue;
            }
            let mut at = 0;
            for segment in line.split('/').filter(|s| !s.is_empty()) {
                at = if segment.contains('{') { tree.param_child(at) } else { tree.fixed_child(at, segment) };
            }
            tree.nodes[at].end = true;
        }
        tree
    }

    fn param_child(&mut self, at: usize) -> usize {
        if let Some(child) = self.nodes[at].param {
            return child;
        }
        self.nodes.push(Node::default());
        let child = self.nodes.len() - 1;
        self.nodes[at].param = Some(child);
        child
    }

    fn fixed_child(&mut self, at: usize, segment: &str) -> usize {
        if let Some(&(_, child)) = self.nodes[at].fixed.get(&canon(segment)) {
            return child;
        }
        self.nodes.push(Node::default());
        let child = self.nodes.len() - 1;
        self.nodes[at].fixed.insert(canon(segment), (segment.to_owned(), child));
        child
    }

    /// Returns the rewritten `path?query`, or `None` when nothing changes.
    fn rewrite(&self, path: &str, query: &str) -> Option<String> {
        let mut out = String::with_capacity(path.len() + query.len() + 16);
        let mut at = Some(0);
        for segment in path.split('/').filter(|s| !s.is_empty()) {
            out.push('/');
            let node = at.map(|i| &self.nodes[i]);
            // Fixed segments win over parameters, like the router; no backtracking...
            match node.and_then(|n| n.fixed.get(&canon(segment))) {
                Some((form, child)) => {
                    out.push_str(form);
                    at = Some(*child);
                }
                None => {
                    out.push_str(segment);
                    at = node.and_then(|n| n.param);
                }
            }
        }
        if path.ends_with('/') && path.len() > 1 {
            out.push('/');
        }
        if out.is_empty() || !at.is_some_and(|i| self.nodes[i].end) {
            out = path.to_owned();
        }
        if !query.is_empty() {
            // The SDK repeats a key per list item (`includeItemTypes=Movie&includeItemTypes=Series`): one comma list.
            let web = out == "/web" || out.starts_with("/web/");
            let mut pairs: Vec<(String, Option<String>)> = Vec::new();
            for pair in query.split('&') {
                let (key, value) = pair.split_once('=').map_or((pair, None), |(k, v)| (k, Some(v)));
                // Our own API keys missing from Jellyfin's list are camelCase too; web pages and auth keys keep theirs.
                let ours = key.contains('_') && !web && canon(key) != "apikey" && !self.keys.contains_key(&canon(key));
                let key = match self.keys.get(&canon(key)) {
                    Some(known) => known.clone(),
                    None if ours => camel(key),
                    None => key.to_owned(),
                };
                match (pairs.iter_mut().find(|(k, _)| *k == key), value) {
                    (Some((_, Some(list))), Some(value)) => *list = format!("{list},{value}"),
                    _ => pairs.push((key, value.map(str::to_owned))),
                }
            }
            let pairs: Vec<String> = pairs.into_iter().map(|(k, v)| v.map_or(k.clone(), |v| format!("{k}={v}"))).collect();
            out.push('?');
            out.push_str(&pairs.join("&"));
        }
        let unchanged = if query.is_empty() { out == path } else { out.strip_prefix(path).and_then(|rest| rest.strip_prefix('?')) == Some(query) };
        (!unchanged).then_some(out)
    }
}

fn canon(s: &str) -> String {
    s.bytes().filter(|b| *b != b'_').map(|b| b.to_ascii_lowercase() as char).collect()
}

fn camel(s: &str) -> String {
    let mut words = s.split('_');
    let first = words.next().unwrap_or_default().to_owned();
    words.fold(first, |acc, w| acc + &w[..w.len().min(1)].to_ascii_uppercase() + w.get(1..).unwrap_or_default())
}

pub(crate) fn snake(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len() + 4);
    for (i, &c) in chars.iter().enumerate() {
        let after_lower = i > 0 && (chars[i - 1].is_ascii_lowercase() || chars[i - 1].is_ascii_digit());
        let acronym_end = i > 0 && chars[i - 1].is_ascii_uppercase() && chars.get(i + 1).is_some_and(char::is_ascii_lowercase);
        if c.is_ascii_uppercase() && (after_lower || acronym_end) {
            out.push('_');
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Method, TREE, legacy};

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

    fn rw(path: &str, query: &str) -> String {
        TREE.rewrite(path, query).unwrap_or_else(|| format!("{path}{}{query}", if query.is_empty() { "" } else { "?" }))
    }

    #[test]
    fn rewrites_paths_and_keys_but_not_values() {
        assert_eq!(rw("/useritems/resume", "UserId=AbC&enableImages=True"), "/UserItems/Resume?userId=AbC&enableImages=True");
        assert_eq!(rw("/user_items/resume", ""), "/UserItems/Resume");
        assert_eq!(rw("/persons/Tom%20Hanks", ""), "/Persons/Tom%20Hanks");
        assert_eq!(rw("/videos/AB12/HLS1/main/0.ts", ""), "/Videos/AB12/hls1/main/0.ts");
        assert_eq!(rw("/users/authenticatebyname", ""), "/Users/AuthenticateByName");
        assert_eq!(rw("/users/5A3B/items/latest", "parent_id=X"), "/Users/5A3B/Items/Latest?parentId=X");
        assert_eq!(rw("/web/items/X", "api_key=K&position_seconds=1"), "/web/items/X?api_key=K&position_seconds=1");
        assert_eq!(rw("/Items", "api_key=K&own_key=1"), "/Items?api_key=K&ownKey=1");
        assert_eq!(rw("/Items", "includeItemTypes=Movie&IncludeItemTypes=Series&limit=5"), "/Items?includeItemTypes=Movie,Series&limit=5");
        assert_eq!(rw("/", ""), "/");
        assert_eq!(rw("/libraries/libpgs.worker.js", ""), "/libraries/libpgs.worker.js");
        assert!(TREE.rewrite("/UserItems/Resume", "userId=1").is_none());
    }
}
