//! MDBList's list items, a page at a time, in the two shapes its answer takes.

use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::{Request, encode, host};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::source::Source;

const API: &str = "https://api.mdblist.com";
/// Items per page: the most MDBList answers at once.
pub const LIMIT: usize = 1000;
/// Seconds a list's items are kept in the store before MDBList is asked again.
const TTL: u64 = 3 * 3600;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Movie,
    Show,
}

/// The ids of an item, as text: a number is kept as its digits.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ids {
    pub tmdb: Option<String>,
    pub imdb: Option<String>,
    pub tvdb: Option<String>,
}

impl Ids {
    pub fn get(&self, name: &str) -> Option<&str> {
        match name {
            "tmdb" => self.tmdb.as_deref(),
            "imdb" => self.imdb.as_deref(),
            "tvdb" => self.tvdb.as_deref(),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub kind: Kind,
    pub ids: Ids,
}

/// One answer: its entries, and how many items it counted (those of an unknown kind included).
pub struct Page {
    pub entries: Vec<Entry>,
    pub size: usize,
}

fn id(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn entry(kind: Kind, item: &Value) -> Entry {
    let ids = &item["ids"];
    Entry { kind, ids: Ids { tmdb: id(&ids["tmdb"]), imdb: id(&ids["imdb"]), tvdb: id(&ids["tvdb"]) } }
}

fn section(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or(&[])
}

/// `movies` and `shows` arrays, or one flat array whose items say `mediatype`. An error answer is refused,
/// so that it cannot look like an empty list.
pub fn parse(body: &Value) -> Result<Page, String> {
    if let Some(items) = body.as_array() {
        let entries = items
            .iter()
            .filter_map(|item| {
                let kind = match item["mediatype"].as_str()? {
                    "movie" => Kind::Movie,
                    "show" => Kind::Show,
                    _ => return None,
                };
                Some(entry(kind, item))
            })
            .collect();
        return Ok(Page { entries, size: items.len() });
    }
    if body.get("movies").is_none() && body.get("shows").is_none() {
        return Err("MDBList answered something else than a list".into());
    }
    let (movies, shows) = (section(&body["movies"]), section(&body["shows"]));
    let entries = movies.iter().map(|i| entry(Kind::Movie, i)).chain(shows.iter().map(|i| entry(Kind::Show, i))).collect();
    Ok(Page { entries, size: movies.len() + shows.len() })
}

/// Asks the pages in turn, each after the entries counted so far, while a page comes back full.
pub fn collect(mut page: impl FnMut(usize) -> Result<Page, String>) -> Result<Vec<Entry>, String> {
    let mut all = Vec::new();
    let mut offset = 0;
    loop {
        let Page { entries, size } = page(offset)?;
        all.extend(entries);
        if size < LIMIT {
            return Ok(all);
        }
        offset += size;
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The list's items, as stored when they are less than `TTL` old, else read from MDBList and stored.
pub fn fetch_all(key: &str, source: &Source) -> Result<Vec<Entry>, String> {
    let cache = format!("mdblist:{}", source.path());
    if let Some((at, entries)) = host::get(&cache).and_then(|b| serde_json::from_slice::<(u64, Vec<Entry>)>(&b).ok()) {
        if now().saturating_sub(at) < TTL {
            return Ok(entries);
        }
    }
    let entries = collect(|offset| {
        let url = format!("{API}/{}/items?apikey={}&limit={LIMIT}&offset={offset}", source.path(), encode(key));
        parse(&host::fetch(&Request::get(&url))?.parse::<Value>()?)
    })?;
    host::set(&cache, &serde_json::to_vec(&(now(), &entries)).unwrap_or_default());
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn movie() -> Entry {
        Entry { kind: Kind::Movie, ids: Ids::default() }
    }

    #[test]
    fn reads_the_object_shape() {
        let page = parse(&json!({"movies": [{"ids": {"tmdb": 27205, "imdb": "tt1375666", "tvdb": null}}], "shows": [{"ids": {"tvdb": "81189"}}]})).unwrap();
        assert_eq!(page.size, 2);
        assert_eq!(page.entries[0], Entry { kind: Kind::Movie, ids: Ids { tmdb: Some("27205".into()), imdb: Some("tt1375666".into()), tvdb: None } });
        assert_eq!(page.entries[1].kind, Kind::Show);
        assert_eq!(page.entries[1].ids.tvdb.as_deref(), Some("81189"));
    }

    #[test]
    fn reads_the_flat_shape_and_skips_other_kinds() {
        let page = parse(&json!([{"mediatype": "movie", "ids": {"tmdb": 1}}, {"mediatype": "person", "ids": {}}, {"mediatype": "show", "ids": {"imdb": "tt2"}}])).unwrap();
        assert_eq!(page.size, 3);
        assert_eq!(page.entries.len(), 2);
        assert_eq!(page.entries[1].kind, Kind::Show);
        assert_eq!(page.entries[1].ids.imdb.as_deref(), Some("tt2"));
    }

    #[test]
    fn refuses_an_error_answer() {
        assert!(parse(&json!({"error": "Invalid API key"})).is_err());
        assert!(parse(&json!("oops")).is_err());
    }

    #[test]
    fn pages_go_on_while_a_page_is_full() {
        let mut asked = Vec::new();
        let all = collect(|offset| {
            asked.push(offset);
            Ok(if offset == 0 { Page { entries: vec![movie()], size: LIMIT } } else { Page { entries: vec![movie()], size: 3 } })
        })
        .unwrap();
        assert_eq!(asked, vec![0, LIMIT]);
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn a_failed_page_fails_the_list() {
        assert!(collect(|_| Err("offline".into())).is_err());
    }
}
