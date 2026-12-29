use std::collections::HashMap;
use std::sync::LazyLock;

use crate::names::{camel, canon};

pub(crate) static TREE: LazyLock<Tree> = LazyLock::new(|| Tree::new(include_str!("../../../../resources/jellyfin/routes.txt")));

#[derive(Default)]
struct Node {
    fixed: HashMap<String, (String, usize)>,
    param: Option<usize>,
    /// A template ends here: a path that stops elsewhere (`/libraries/x.js`) is no route and keeps its casing.
    end: bool,
}

pub(crate) struct Tree {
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
    pub(crate) fn rewrite(&self, path: &str, query: &str) -> Option<String> {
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

#[cfg(test)]
mod tests {
    use super::TREE;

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

    #[test]
    fn path_already_in_route_casing_is_left_alone() {
        assert!(TREE.rewrite("/UserItems/Resume", "").is_none());
    }

    #[test]
    fn mixed_case_path_takes_the_route_casing() {
        assert_eq!(rw("/uSERitems/RESUME", ""), "/UserItems/Resume");
    }

    #[test]
    fn unknown_route_keeps_its_casing() {
        assert_eq!(rw("/NoSuchRoute/Thing", ""), "/NoSuchRoute/Thing");
    }

    #[test]
    fn identifier_keeps_its_casing_even_when_it_is_a_route_word() {
        assert_eq!(rw("/videos/UserItems/hls1/main/0.ts", ""), "/Videos/UserItems/hls1/main/0.ts");
    }

    #[test]
    fn encoded_query_values_are_kept() {
        assert_eq!(rw("/Items", "search_term=Tom%26Jerry%3D1"), "/Items?searchTerm=Tom%26Jerry%3D1");
    }

    #[test]
    fn unknown_query_key_keeps_its_name() {
        assert!(TREE.rewrite("/Items", "Unknown=1").is_none());
    }

    #[test]
    fn empty_path_is_left_alone() {
        assert!(TREE.rewrite("", "").is_none());
    }
}
