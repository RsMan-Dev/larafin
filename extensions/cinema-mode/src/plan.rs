//! The pure parts of the intros: what is accepted, the queries asked, and the list played.

/// Movies always; episodes when the administrator asks for them.
pub fn accepts(kind: &str, episodes: bool) -> bool {
    kind == "Movie" || (episodes && kind == "Episode")
}

pub fn trailers_query(user: &str, limit: usize, unwatched_only: bool) -> String {
    let played = if unwatched_only { "&IsPlayed=false" } else { "" };
    format!("/Users/{user}/Items?IncludeItemTypes=Movie&Recursive=true&SortBy=Random&Limit={limit}{played}")
}

pub fn preroll_query(user: &str, parent: &str) -> String {
    format!("/Users/{user}/Items?ParentId={parent}&Recursive=true&MediaTypes=Video&SortBy=Random&Limit=1")
}

/// The trailers in order, at most `max`, then the pre-roll; the item itself and repeats are left out.
pub fn assemble(item: &str, trailers: Vec<String>, preroll: Option<String>, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in trailers {
        if out.len() < max && id != item && !out.contains(&id) {
            out.push(id);
        }
    }
    if let Some(id) = preroll.filter(|id| id.as_str() != item && !out.contains(id)) {
        out.push(id);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn accepts_movies_and_episodes_when_asked() {
        assert!(accepts("Movie", false));
        assert!(!accepts("Episode", false));
        assert!(accepts("Episode", true));
        assert!(!accepts("Series", true));
    }

    #[test]
    fn queries() {
        assert_eq!(trailers_query("u1", 10, true), "/Users/u1/Items?IncludeItemTypes=Movie&Recursive=true&SortBy=Random&Limit=10&IsPlayed=false");
        assert_eq!(trailers_query("u1", 10, false), "/Users/u1/Items?IncludeItemTypes=Movie&Recursive=true&SortBy=Random&Limit=10");
        assert_eq!(preroll_query("u1", "p2"), "/Users/u1/Items?ParentId=p2&Recursive=true&MediaTypes=Video&SortBy=Random&Limit=1");
    }

    #[test]
    fn assembles_trailers_then_preroll() {
        assert_eq!(assemble("m", ids(&["a", "m", "a", "b", "c"]), Some("p".into()), 2), ids(&["a", "b", "p"]));
        assert_eq!(assemble("m", ids(&["a"]), Some("a".into()), 2), ids(&["a"]));
        assert_eq!(assemble("m", ids(&["a", "b"]), None, 0), Vec::<String>::new());
        assert_eq!(assemble("m", Vec::new(), Some("p".into()), 0), ids(&["p"]));
    }
}
