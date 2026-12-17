//! Outside popularity from TMDB: trending, popular, top rated, and what is popular on a streaming service,
//! each a ranked list of `m<id>` (movie) and `t<id>` (show) kept a day.

use std::cell::Cell;
use std::collections::HashMap;

use larafin_sdk::{LogLevel, Request, host};
use serde::{Deserialize, Serialize};

/// TMDB's watch provider ids for the usual services; any other id is accepted as a number.
const SERVICES: [(&str, u32, &str); 8] = [
    ("netflix", 8, "Netflix"),
    ("prime", 119, "Prime Video"),
    ("disney", 337, "Disney+"),
    ("canal", 381, "Canal+"),
    ("apple", 350, "Apple TV+"),
    ("max", 1899, "Max"),
    ("paramount", 531, "Paramount+"),
    ("crunchyroll", 283, "Crunchyroll"),
];

/// Once TMDB is down or limits the calls (no answer, 429, 5xx), it is left alone for this long, in seconds.
const PAUSE: u32 = 900;
/// Seconds an empty list is kept: shorter than a day, so TMDB is asked again sooner than for a full one.
const EMPTY: u32 = 3600;
/// TMDB's documented limit, about 40 requests a second; each extension has its own counter, so 13 a second (a third).
const RATE: (u32, u32) = (13, 1);

/// Statuses that mean TMDB is down or limiting the calls; any other failure is about one title.
fn outage(status: u16) -> bool {
    status == 429 || status >= 500
}

#[derive(Debug, PartialEq)]
enum Verdict {
    /// A list, kept as it is.
    Cache,
    /// TMDB is down or limits the calls: an empty list, not kept.
    NoCache,
    /// A refused key or request: an empty list, not kept, and an error in the log.
    Error,
}

fn verdict(status: u16) -> Verdict {
    match status {
        200..=299 | 404 => Verdict::Cache,
        _ if outage(status) => Verdict::NoCache,
        _ => Verdict::Error,
    }
}

#[derive(Deserialize)]
struct Refusal {
    status_message: Option<String>,
}

/// TMDB's `status_message` for a failed call, else the status.
fn refusal(status: u16, body: &[u8]) -> String {
    serde_json::from_slice::<Refusal>(body).ok().and_then(|r| r.status_message).unwrap_or_else(|| format!("HTTP {status}"))
}

/// Where the pause is kept: per key, so a corrected key is tried at once.
fn down(key: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    key.trim().hash(&mut hash);
    format!("tmdb:down:{:x}", hash.finish())
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

pub struct Tmdb {
    pub key: String,
    pub region: String,
    pub language: String,
    pub day: i64,
    /// Until when TMDB is paused, in seconds since 1970; 0 when it answers.
    pub down: Cell<u64>,
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    results: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    id: u64,
    media_type: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Kept {
    day: i64,
    ids: Vec<String>,
}

/// One source of a shelf: `trending`, `popular`, `top`, a service name or id, with an optional `*weight`.
pub struct Source {
    pub name: String,
    pub weight: f64,
}

impl Source {
    pub fn parse(text: &str) -> Source {
        let (name, weight) = text.split_once('*').map_or((text, 1.0), |(n, w)| (n, w.parse().unwrap_or(1.0)));
        Source { name: name.trim().trim_start_matches("provider:").to_lowercase(), weight }
    }

    fn service(&self) -> Option<(u32, String)> {
        SERVICES
            .iter()
            .find(|(alias, id, _)| *alias == self.name || id.to_string() == self.name)
            .map(|(_, id, label)| (*id, (*label).to_owned()))
            .or_else(|| self.name.parse().ok().map(|id| (id, format!("service {id}"))))
    }

    /// What a shelf of this source is called: the name of a generic source (the client translates it), else the service's label.
    pub fn label(&self) -> String {
        match self.name.as_str() {
            "trending" | "popular" | "top" => self.name.clone(),
            _ => self.service().map_or_else(|| self.name.clone(), |(_, label)| label),
        }
    }
}

impl Tmdb {
    pub fn new(key: &str, region: &str, language: &str, day: i64) -> Tmdb {
        let until = host::cache_get(&down(key)).and_then(|until| until.parse::<u64>().ok()).filter(|u| *u > now());
        Tmdb { key: key.trim().into(), region: region.into(), language: language.into(), day, down: Cell::new(until.unwrap_or(0)) }
    }

    fn get(&self, path: &str, query: &str) -> Vec<Entry> {
        if self.down.get() > 0 {
            return Vec::new();
        }
        let bearer = self.key.len() > 40;
        let auth = if bearer { String::new() } else { format!("&api_key={}", self.key) };
        let url = format!("https://api.themoviedb.org/3{path}?language={}&region={}{query}{auth}", self.language, self.region);
        let mut request = Request::get(&url).with_header("accept", "application/json");
        if bearer {
            request = request.with_header("authorization", &format!("Bearer {}", self.key));
        }
        if !host::wait_turn("rate", RATE.0, RATE.1, 20) {
            host::log(LogLevel::Warn, &format!("TMDB {path}: no turn within 20 s"));
            // the rest of this pass gives up and its short list is not kept, without pausing TMDB for later passes
            self.down.set(now());
            return Vec::new();
        }
        let response = match host::fetch(&request) {
            Ok(r) => r,
            Err(e) => return self.pause(path, &e, LogLevel::Warn),
        };
        match verdict(response.status) {
            Verdict::Cache => response.parse::<Page>().map_or_else(
                |e| {
                    host::log(LogLevel::Warn, &format!("TMDB {path}: {e}"));
                    Vec::new()
                },
                |page| page.results,
            ),
            Verdict::NoCache => self.pause(path, &format!("HTTP {}", response.status), LogLevel::Warn),
            Verdict::Error => self.pause(path, &refusal(response.status, &response.body), LogLevel::Error),
        }
    }

    /// Nothing is asked of TMDB for a while, and nothing is kept; the key never reaches the log.
    fn pause(&self, path: &str, error: &str, level: LogLevel) -> Vec<Entry> {
        self.down.set(now() + u64::from(PAUSE));
        host::cache_put(&down(&self.key), &self.down.get().to_string(), PAUSE);
        host::log(level, &format!("TMDB {path}: {}", error.replace(&self.key, "***")));
        Vec::new()
    }

    /// Three pages of a list, movies and shows tagged; `kind` when the list holds one kind only.
    fn list(&self, path: &str, query: &str, kind: Option<char>) -> Vec<String> {
        (1..=3)
            .flat_map(|page| self.get(path, &format!("{query}&page={page}")))
            .filter_map(|e| {
                let k = kind.or(match e.media_type.as_deref() {
                    Some("movie") => Some('m'),
                    Some("tv") => Some('t'),
                    _ => None,
                })?;
                Some(format!("{k}{}", e.id))
            })
            .collect()
    }

    fn cached(&self, key: &str, fetch: impl FnOnce() -> Vec<String>) -> Vec<String> {
        let key = format!("tmdb:{}:{key}", self.region);
        let kept = host::get(&key).and_then(|b| serde_json::from_slice::<Kept>(&b).ok());
        if let Some(kept) = kept.as_ref().filter(|k| k.day == self.day) {
            return kept.ids.clone();
        }
        let empty = format!("{key}:empty");
        if host::cache_get(&empty).is_some() {
            return Vec::new();
        }
        let ids = fetch();
        if self.down.get() > 0 {
            // A list cut short is not kept; an older one beats none.
            return kept.map_or(ids, |k| k.ids);
        }
        if ids.is_empty() {
            host::cache_put(&empty, "1", EMPTY);
        } else {
            host::set(&key, &serde_json::to_vec(&Kept { day: self.day, ids: ids.clone() }).unwrap_or_default());
        }
        ids
    }

    /// The source's titles, most popular first.
    pub fn ranked(&self, source: &Source) -> Vec<String> {
        if self.key.is_empty() {
            return Vec::new();
        }
        let both = |movie: &str, tv: &str, query: &str| interleave(self.list(movie, query, Some('m')), self.list(tv, query, Some('t')));
        self.cached(&source.name, || match source.name.as_str() {
            "trending" => self.list("/trending/all/week", "", None),
            "popular" => both("/movie/popular", "/tv/popular", ""),
            "top" => both("/movie/top_rated", "/tv/top_rated", ""),
            _ => source.service().map_or_else(Vec::new, |(id, _)| {
                let query = format!("&with_watch_providers={id}&watch_region={}&sort_by=popularity.desc", self.region);
                both("/discover/movie", "/discover/tv", &query)
            }),
        })
    }

    /// TMDB's recommendations for one title (`m<id>` or `t<id>`).
    pub fn recommended(&self, title: &str) -> Vec<String> {
        if self.key.is_empty() || title.len() < 2 {
            return Vec::new();
        }
        let (kind, id) = title.split_at(1);
        let path = format!("/{}/{id}/recommendations", if kind == "t" { "tv" } else { "movie" });
        self.cached(&format!("rec:{title}"), || self.get(&path, "").into_iter().map(|e| format!("{kind}{}", e.id)).collect())
    }
}

fn interleave(a: Vec<String>, b: Vec<String>) -> Vec<String> {
    let mut out = Vec::with_capacity(a.len() + b.len());
    let (mut a, mut b) = (a.into_iter(), b.into_iter());
    loop {
        match (a.next(), b.next()) {
            (None, None) => return out,
            (x, y) => out.extend(x.into_iter().chain(y)),
        }
    }
}

/// Reciprocal rank fusion of weighted lists, scaled so the best title is 1.
pub fn fuse(lists: &[(Vec<String>, f64)]) -> HashMap<String, f64> {
    let mut score: HashMap<String, f64> = HashMap::new();
    for (list, weight) in lists {
        for (rank, id) in list.iter().enumerate() {
            *score.entry(id.clone()).or_default() += weight / (60.0 + rank as f64);
        }
    }
    let best = score.values().copied().fold(0.0, f64::max).max(1e-9);
    score.values_mut().for_each(|v| *v /= best);
    score
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_read_names_ids_and_weights() {
        let s = Source::parse("Netflix*2");
        assert_eq!((s.service(), s.weight), (Some((8, "Netflix".into())), 2.0));
        assert_eq!(Source::parse("provider:119").label(), "Prime Video");
        assert_eq!(Source::parse("trending").label(), "trending");
    }

    #[test]
    fn only_outages_pause_tmdb() {
        assert!(outage(429) && outage(503) && outage(500));
        assert!(!outage(200) && !outage(401) && !outage(404));
    }

    #[test]
    fn a_refused_key_is_an_error_never_an_empty_list_kept() {
        assert_eq!(verdict(401), Verdict::Error);
        assert_eq!(verdict(429), Verdict::NoCache);
        assert_eq!(verdict(200), Verdict::Cache);
        assert_eq!(verdict(404), Verdict::Cache);
        let body = br#"{"status_code":7,"status_message":"Invalid API key: You must be granted a valid key.","success":false}"#;
        assert_eq!(refusal(401, body), "Invalid API key: You must be granted a valid key.");
        assert_eq!(refusal(401, b"<html>"), "HTTP 401");
    }

    #[test]
    fn fusion_favours_titles_high_in_several_lists() {
        let ids = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let fused = fuse(&[(ids(&["m1", "m2", "m3"]), 1.0), (ids(&["m2", "t9"]), 1.0)]);
        assert_eq!(fused["m2"], 1.0);
        assert!(fused["m1"] > fused["t9"] && fused["t9"] > 0.0);
        assert_eq!(interleave(ids(&["a", "b", "c"]), ids(&["x"])), ids(&["a", "x", "b", "c"]));
    }
}
