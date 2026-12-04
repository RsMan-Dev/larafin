//! Jellyfin clients send paths and query keys in any casing (`/Users/AuthenticateByName`,
//! `/videos/{id}/hls1/main/0.ts`, `?userId=`); ASP.NET ignores case. Our routes are snake_case,
//! so this global layer rewrites known path segments and query keys, leaving values untouched.

use std::collections::HashMap;
use std::sync::LazyLock;

use http::Request;
use laravel::axum::extract::OriginalUri;
use http::uri::{PathAndQuery, Uri};

static TREE: LazyLock<Tree> = LazyLock::new(|| Tree::new(include_str!("../../resources/jellyfin/routes.txt")));

pub fn rewrite<B>(mut request: Request<B>) -> Request<B> {
    let uri = request.uri();
    let Some(rewritten) = TREE.rewrite(uri.path(), uri.query().unwrap_or("")) else { return request };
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

#[derive(Default)]
struct Node {
    fixed: HashMap<String, (String, usize)>,
    param: Option<usize>,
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
                    tree.keys.insert(canon(key), snake(key));
                }
                continue;
            }
            let mut at = 0;
            for segment in line.split('/').filter(|s| !s.is_empty()) {
                at = if segment.contains('{') { tree.param_child(at) } else { tree.fixed_child(at, segment) };
            }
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
        self.nodes[at].fixed.insert(canon(segment), (snake(segment), child));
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
                Some((snake, child)) => {
                    out.push_str(snake);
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
        if out.is_empty() {
            out.push('/');
        }
        if !query.is_empty() {
            // The SDK repeats a key per list item (`includeItemTypes=Movie&includeItemTypes=Series`): one comma list.
            let mut pairs: Vec<(&str, Option<String>)> = Vec::new();
            for pair in query.split('&') {
                let (key, value) = pair.split_once('=').map_or((pair, None), |(k, v)| (k, Some(v)));
                let key = self.keys.get(&canon(key)).map_or(key, String::as_str);
                match (pairs.iter_mut().find(|(k, _)| *k == key), value) {
                    (Some((_, Some(list))), Some(value)) => *list = format!("{list},{value}"),
                    _ => pairs.push((key, value.map(str::to_owned))),
                }
            }
            let pairs: Vec<String> = pairs.into_iter().map(|(k, v)| v.map_or(k.to_owned(), |v| format!("{k}={v}"))).collect();
            out.push('?');
            out.push_str(&pairs.join("&"));
        }
        let original = if query.is_empty() { path.to_owned() } else { format!("{path}?{query}") };
        (out != original).then_some(out)
    }
}

fn canon(s: &str) -> String {
    s.bytes().filter(|b| *b != b'_').map(|b| b.to_ascii_lowercase() as char).collect()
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
    use super::TREE;

    fn rw(path: &str, query: &str) -> String {
        TREE.rewrite(path, query).unwrap_or_else(|| format!("{path}{}{query}", if query.is_empty() { "" } else { "?" }))
    }

    #[test]
    fn rewrites_paths_and_keys_but_not_values() {
        assert_eq!(rw("/UserItems/Resume", "userId=AbC&enableImages=True"), "/user_items/resume?user_id=AbC&enable_images=True");
        assert_eq!(rw("/useritems/resume", ""), "/user_items/resume");
        assert_eq!(rw("/Persons/Tom%20Hanks", ""), "/persons/Tom%20Hanks");
        assert_eq!(rw("/videos/AB12/hls1/main/0.ts", ""), "/videos/AB12/hls1/main/0.ts");
        assert_eq!(rw("/Users/AuthenticateByName", ""), "/users/authenticate_by_name");
        assert_eq!(rw("/Users/5A3B/Items/Latest", "ParentId=X"), "/users/5A3B/items/latest?parent_id=X");
        assert_eq!(rw("/web/items/X", "api_key=K"), "/web/items/X?api_key=K");
        assert_eq!(rw("/Items", "includeItemTypes=Movie&IncludeItemTypes=Series&limit=5"), "/items?include_item_types=Movie,Series&limit=5");
        assert_eq!(rw("/", ""), "/");
        assert_eq!(rw("/items/AB/images/Primary", "maxWidth=10"), "/items/AB/images/Primary?max_width=10");
        assert!(TREE.rewrite("/user_items/resume", "user_id=1").is_none());
    }
}
