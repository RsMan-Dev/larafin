//! Which library items a list holds, by ids only: a movie by its TMDB or IMDb id, a series by its TVDB, TMDB or IMDb id.

use std::collections::HashSet;

use crate::api::{Entry, Ids, Kind};

#[derive(Default)]
pub struct Index {
    movies: HashSet<String>,
    shows: HashSet<String>,
}

impl Index {
    pub fn new(entries: &[Entry]) -> Index {
        let mut index = Index::default();
        for entry in entries {
            let set = match entry.kind {
                Kind::Movie => &mut index.movies,
                Kind::Show => &mut index.shows,
            };
            set.extend(["tmdb", "imdb", "tvdb"].into_iter().filter_map(|name| entry.ids.get(name).map(|v| format!("{name}:{v}"))));
        }
        index
    }

    /// Whether the list holds the item: one of the ids the item and the list share is enough.
    pub fn holds(&self, kind: Kind, ids: &Ids) -> bool {
        let (set, names): (&HashSet<String>, &[&str]) = match kind {
            Kind::Movie => (&self.movies, &["tmdb", "imdb"]),
            Kind::Show => (&self.shows, &["tvdb", "tmdb", "imdb"]),
        };
        names.iter().any(|name| ids.get(name).is_some_and(|v| set.contains(&format!("{name}:{v}"))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(tmdb: Option<&str>, imdb: Option<&str>, tvdb: Option<&str>) -> Ids {
        Ids { tmdb: tmdb.map(Into::into), imdb: imdb.map(Into::into), tvdb: tvdb.map(Into::into) }
    }

    #[test]
    fn a_movie_matches_by_tmdb_or_imdb() {
        let index = Index::new(&[Entry { kind: Kind::Movie, ids: ids(Some("27205"), Some("tt1375666"), None) }]);
        assert!(index.holds(Kind::Movie, &ids(Some("27205"), None, None)));
        assert!(index.holds(Kind::Movie, &ids(None, Some("tt1375666"), None)));
        assert!(!index.holds(Kind::Movie, &ids(Some("1"), None, None)));
    }

    #[test]
    fn a_series_matches_by_tvdb_tmdb_or_imdb() {
        let index = Index::new(&[Entry { kind: Kind::Show, ids: ids(Some("1399"), Some("tt0944947"), Some("121361")) }]);
        assert!(index.holds(Kind::Show, &ids(None, None, Some("121361"))));
        assert!(index.holds(Kind::Show, &ids(Some("1399"), None, None)));
        assert!(index.holds(Kind::Show, &ids(None, Some("tt0944947"), None)));
        assert!(!index.holds(Kind::Show, &ids(None, None, None)));
    }

    #[test]
    fn a_show_entry_never_holds_a_movie() {
        let index = Index::new(&[Entry { kind: Kind::Show, ids: ids(Some("5"), None, None) }]);
        assert!(!index.holds(Kind::Movie, &ids(Some("5"), None, None)));
    }
}
