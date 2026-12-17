//! The TMDB collection of each movie, asked once and kept for 30 days.

use larafin_sdk::{LogLevel, Request, host};
use serde::{Deserialize, Serialize};

use crate::plan::Collection;

const KEPT: u64 = 30 * 24 * 3600;
/// TMDB's documented limit, about 40 requests a second; each extension has its own counter, so 13 a second (a third).
const RATE: (u32, u32) = (13, 1);
/// The error of a sync stopped by TMDB: a key it refuses (401) or calls it limits (429).
pub const STOP: &str = "TMDB refused the key or limits the calls";

#[derive(Deserialize)]
struct Movie {
    belongs_to_collection: Option<Collection>,
}

#[derive(Serialize, Deserialize)]
struct Kept {
    at: u64,
    collection: Option<Collection>,
}

pub struct Tmdb {
    key: String,
    language: String,
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Statuses that stop the sync for this pass: the key is refused, or the calls are limited.
fn stops(status: u16) -> bool {
    status == 401 || status == 429
}

impl Tmdb {
    pub fn new(key: &str, language: &str) -> Tmdb {
        Tmdb { key: key.trim().into(), language: language.into() }
    }

    /// The movie's collection, `None` when it has none. A movie is asked again only after its kept answer is 30 days old.
    pub fn collection(&self, movie: &str) -> Result<Option<Collection>, String> {
        if movie.is_empty() || !movie.bytes().all(|b| b.is_ascii_digit()) {
            return Ok(None);
        }
        let key = format!("movie:{movie}");
        let kept = host::get(&key).and_then(|b| serde_json::from_slice::<Kept>(&b).ok());
        if let Some(kept) = kept.filter(|k| now() < k.at + KEPT) {
            return Ok(kept.collection);
        }
        let collection = self.ask(movie)?;
        let kept = Kept { at: now(), collection: collection.clone() };
        host::set(&key, &serde_json::to_vec(&kept).unwrap_or_default());
        Ok(collection)
    }

    /// The movie's collection request, in the configured language; the key goes in the query only when it is short.
    fn url(&self, movie: &str) -> String {
        let query = if self.key.len() > 40 { String::new() } else { format!("&api_key={}", self.key) };
        format!("https://api.themoviedb.org/3/movie/{movie}?language={}{query}", self.language)
    }

    fn ask(&self, movie: &str) -> Result<Option<Collection>, String> {
        let bearer = self.key.len() > 40;
        let mut request = Request::get(&self.url(movie)).with_header("accept", "application/json");
        if bearer {
            request = request.with_header("authorization", &format!("Bearer {}", self.key));
        }
        if !host::wait_turn("rate", RATE.0, RATE.1, 20) {
            host::log(LogLevel::Warn, &format!("tmdb-collections: movie {movie}: no turn within 20 s, sync stopped"));
            return Err(STOP.into());
        }
        let answer = host::fetch(&request).map_err(|e| self.hide(e))?;
        match answer.status {
            404 => Ok(None),
            status if stops(status) => {
                host::log(LogLevel::Warn, &format!("tmdb-collections: movie {movie}: HTTP {status}, sync stopped"));
                Err(STOP.into())
            }
            200..=299 => answer.parse::<Movie>().map(|m| m.belongs_to_collection).map_err(|e| self.hide(e)),
            status => Err(format!("TMDB answered {status}")),
        }
    }

    /// Errors may echo the request: the key never leaves through them.
    fn hide(&self, text: String) -> String {
        text.replace(self.key.as_str(), "***")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answer_names_the_collection_or_none() {
        let with: Movie = serde_json::from_str(r#"{"id":1,"belongs_to_collection":{"id":10,"name":"Saga","poster_path":null}}"#).unwrap();
        let without: Movie = serde_json::from_str(r#"{"id":2,"belongs_to_collection":null}"#).unwrap();
        assert_eq!(with.belongs_to_collection, Some(Collection { id: 10, name: "Saga".into() }));
        assert!(without.belongs_to_collection.is_none());
    }

    #[test]
    fn the_collection_is_asked_in_the_language() {
        assert_eq!(Tmdb::new("abc", "fr-FR").url("550"), "https://api.themoviedb.org/3/movie/550?language=fr-FR&api_key=abc");
    }

    #[test]
    fn a_refused_key_or_limited_calls_stop_the_sync() {
        assert!(stops(401) && stops(429));
        assert!(!stops(404) && !stops(500));
    }
}
