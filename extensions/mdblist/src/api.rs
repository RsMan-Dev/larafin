//! MDBList's list items, a page at a time, in the two shapes its answer takes.

use larafin_sdk::{LogLevel, Request, cached_json, encode, host};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::source::Source;

const API: &str = "https://api.mdblist.com";
/// Items per page: the most MDBList answers at once.
pub const LIMIT: usize = 1000;
/// Seconds a list's items are kept in the cache before MDBList is asked again.
const TTL: u32 = 3 * 3600;
/// Seconds of pause after a 429 that gives no `Retry-After`: the 5-minute window.
const FALLBACK_WAIT: u32 = 300;
/// MDBList's documented limits: 1000 calls a day (free tier), and 1000 every 300 seconds; each call waits its turn under both.
const DAY: (u32, u32) = (1000, 86400);
const RATE: (u32, u32) = (1000, 300);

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

/// What the answer gives for the next page: a cursor, nothing more, or nothing at all (then the offset counts).
#[derive(Debug, PartialEq)]
pub enum Next {
    Cursor(String),
    Done,
    Offset,
}

/// One answer: its entries, how many items it counted (those of an unknown kind included), and the next page.
pub struct Page {
    pub entries: Vec<Entry>,
    pub size: usize,
    pub next: Next,
}

fn id(value: &Value) -> Option<String> {
    match value {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// The ids of a list item: its `ids` when it has them (movies), else its own `id`, `imdb_id` and `tvdb_id` (shows).
fn ids(item: &Value) -> Ids {
    let nested = &item["ids"];
    Ids {
        tmdb: id(&nested["tmdb"]).or_else(|| id(&item["id"])),
        imdb: id(&nested["imdb"]).or_else(|| id(&item["imdb_id"])),
        tvdb: id(&nested["tvdb"]).or_else(|| id(&item["tvdb_id"])),
    }
}

fn entry(kind: Kind, item: &Value) -> Entry {
    Entry { kind, ids: ids(item) }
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
        return Ok(Page { entries, size: items.len(), next: Next::Offset });
    }
    if body.get("movies").is_none() && body.get("shows").is_none() {
        return Err("MDBList answered something else than a list".into());
    }
    let (movies, shows) = (section(&body["movies"]), section(&body["shows"]));
    let entries = movies.iter().map(|i| entry(Kind::Movie, i)).chain(shows.iter().map(|i| entry(Kind::Show, i))).collect();
    let next = match body["next_cursor"].as_str().or(body["pagination"]["next_cursor"].as_str()) {
        Some(cursor) => Next::Cursor(cursor.into()),
        None if body.get("pagination").is_some() || body.get("next_cursor").is_some() => Next::Done,
        None => Next::Offset,
    };
    Ok(Page { entries, size: movies.len() + shows.len(), next })
}

/// Asks the pages in turn, each after the cursor the last answer gave, or else after the items counted so far while a page comes back full.
pub fn collect(mut page: impl FnMut(&str) -> Result<Page, String>) -> Result<Vec<Entry>, String> {
    let mut all = Vec::new();
    let mut query = String::new();
    let mut counted = 0;
    loop {
        let Page { entries, size, next } = page(&query)?;
        all.extend(entries);
        counted += size;
        query = match next {
            Next::Cursor(cursor) => format!("&cursor={}", encode(&cursor)),
            Next::Offset if size == LIMIT => format!("&offset={counted}"),
            _ => return Ok(all),
        };
    }
}

/// The JSON of a 2xx answer; another status is refused without reading its body.
fn read(status: u16, body: &[u8]) -> Result<Value, String> {
    if !(200..300).contains(&status) {
        return Err(format!("HTTP {status}"));
    }
    serde_json::from_slice(body).map_err(|e| e.to_string())
}

fn cache_key(source: &Source) -> String {
    format!("mdblist:{}", source.path())
}

/// Drops the list's cached items, so that the next fetch asks MDBList.
pub fn forget(source: &Source) {
    host::cache_forget(&cache_key(source));
}

/// The list's items, as cached when they are less than `TTL` old, else read from MDBList and cached.
pub fn fetch_all(key: &str, source: &Source) -> Result<Vec<Entry>, String> {
    cached_json(&cache_key(source), TTL, || {
        collect(|query| {
            if host::cache_get("backoff").is_some() {
                return Err("MDBList rate limit: paused".into());
            }
            if !host::wait_turn("day", DAY.0, DAY.1, 0) {
                return Err("MDBList daily limit reached".into());
            }
            if !host::wait_turn("rate", RATE.0, RATE.1, 20) {
                return Err("MDBList busy: no turn within 20 s".into());
            }
            let url = format!("{API}/{}/items?apikey={}&limit={LIMIT}{query}", source.path(), encode(key));
            let response = host::fetch(&Request::get(&url))?;
            if response.status == 429 {
                let wait = response.header("retry-after").and_then(|s| s.parse().ok()).unwrap_or(FALLBACK_WAIT);
                host::cache_put("backoff", "", wait);
            }
            if !(200..300).contains(&response.status) {
                host::log(LogLevel::Error, &format!("mdblist {}: HTTP {}", source.path(), response.status));
            }
            parse(&read(response.status, &response.body)?)
        })
    })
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
        let all = collect(|query| {
            asked.push(query.to_string());
            Ok(if query.is_empty() { Page { entries: vec![movie()], size: LIMIT, next: Next::Offset } } else { Page { entries: vec![movie()], size: 3, next: Next::Offset } })
        })
        .unwrap();
        assert_eq!(asked, vec!["".to_string(), format!("&offset={LIMIT}")]);
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn pages_follow_the_cursor_until_none_is_given() {
        assert_eq!(parse(&json!({"shows": [{"id": 1}], "pagination": {"next_cursor": "abc"}})).unwrap().next, Next::Cursor("abc".into()));
        assert_eq!(parse(&json!({"shows": [], "next_cursor": "abc"})).unwrap().next, Next::Cursor("abc".into()));
        assert_eq!(parse(&json!({"shows": [], "pagination": {"next_cursor": null}})).unwrap().next, Next::Done);
        let mut asked = Vec::new();
        let all = collect(|query| {
            asked.push(query.to_string());
            Ok(match query {
                "" => Page { entries: vec![movie()], size: 1, next: Next::Cursor("abc".into()) },
                _ => Page { entries: vec![movie()], size: LIMIT, next: Next::Done },
            })
        })
        .unwrap();
        assert_eq!(asked, vec!["".to_string(), "&cursor=abc".to_string()]);
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn movies_and_shows_give_their_ids_whatever_the_shape() {
        let page = parse(&json!({
            "movies": [{"id": 917496, "imdb_id": "tt2049403", "tvdb_id": null, "ids": {"mdblist": "m917496", "imdb": "tt2049403", "tmdb": 917496, "tvdb": null}}],
            "shows": [{"id": 258902, "imdb_id": "tt20782190", "tvdb_id": 421968, "mediatype": "show"}]
        }))
        .unwrap();
        assert_eq!(page.entries[0].ids, Ids { tmdb: Some("917496".into()), imdb: Some("tt2049403".into()), tvdb: None });
        assert_eq!(page.entries[1].ids, Ids { tmdb: Some("258902".into()), imdb: Some("tt20782190".into()), tvdb: Some("421968".into()) });
    }

    #[test]
    fn a_rate_limited_answer_is_refused_unread() {
        assert_eq!(read(429, br#"{"error":"Daily API limit exceeded!"}"#), Err("HTTP 429".into()));
        assert_eq!(read(429, b"not json"), Err("HTTP 429".into()));
        assert!(read(200, b"[]").is_ok());
    }

    #[test]
    fn a_forgotten_list_is_the_one_cached() {
        assert_eq!(cache_key(&Source::Id("1".into())), "mdblist:lists/1");
    }

    #[test]
    fn a_failed_page_fails_the_list() {
        assert!(collect(|_| Err("offline".into())).is_err());
    }
}
