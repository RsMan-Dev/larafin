//! TMDB's watch providers of a movie or series, for every country at once, kept for a day.

use std::collections::HashMap;

use larafin_sdk::{Request, cached_json, host};
use serde::{Deserialize, Serialize};

const TTL: u32 = 24 * 3600;
/// TMDB's documented limit, about 40 requests a second; each extension has its own counter, so 13 a second (a third).
const RATE: (u32, u32) = (13, 1);

#[derive(Serialize, Deserialize, Clone)]
pub struct Raw {
    pub results: HashMap<String, Country>,
}

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Country {
    pub link: Option<String>,
    pub flatrate: Vec<Provider>,
    pub free: Vec<Provider>,
    pub ads: Vec<Provider>,
    pub rent: Vec<Provider>,
    pub buy: Vec<Provider>,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Provider {
    pub provider_name: String,
    pub logo_path: Option<String>,
    #[serde(default)]
    pub display_priority: u32,
}

impl Country {
    pub fn list(&self, kind: &str) -> &[Provider] {
        match kind {
            "flatrate" => &self.flatrate,
            "free" => &self.free,
            "ads" => &self.ads,
            "rent" => &self.rent,
            "buy" => &self.buy,
            _ => &[],
        }
    }
}

/// The providers of `kind` (`movie` or `tv`) and TMDB `id`, from the cache while it is a day old.
pub fn providers(kind: &str, id: &str, key: &str) -> Result<Raw, String> {
    cached_json(&format!("tmdb:{kind}:{id}"), TTL, || ask(kind, id, key))
}

/// The error of a key TMDB refuses (HTTP 401), told apart from a service that did not answer.
pub const REFUSED: &str = "TMDB refused the API key";
/// The error of a TMDB that is down or limits the calls: the list is empty, and nothing is kept.
pub const DOWN: &str = "TMDB is down or limits the calls";

fn ask(kind: &str, id: &str, key: &str) -> Result<Raw, String> {
    let bearer = key.len() > 40;
    let query = if bearer { String::new() } else { format!("?api_key={key}") };
    let mut request = Request::get(&format!("https://api.themoviedb.org/3/{kind}/{id}/watch/providers{query}")).with_header("accept", "application/json");
    if bearer {
        request = request.with_header("authorization", &format!("Bearer {key}"));
    }
    if !host::wait_turn("rate", RATE.0, RATE.1, 20) {
        return Err(DOWN.into());
    }
    let answer = host::fetch(&request).map_err(|e| e.replace(key, "***"))?;
    if outage(answer.status) {
        host::log(larafin_sdk::LogLevel::Warn, &format!("TMDB {kind}/{id}: HTTP {}", answer.status));
    }
    read(answer.status, &answer.body).map_err(|e| e.replace(key, "***"))
}

/// Statuses that mean TMDB is down or limiting the calls; any other failure is about one title.
fn outage(status: u16) -> bool {
    status == 429 || status >= 500
}

/// The providers of TMDB's answer. An unknown title (404) has none; the body of a failure is not read as an answer.
fn read(status: u16, body: &[u8]) -> Result<Raw, String> {
    match status {
        200..=299 => serde_json::from_slice(body).map_err(|e| e.to_string()),
        404 => Ok(Raw { results: HashMap::new() }),
        401 => Err(REFUSED.into()),
        _ if outage(status) => Err(DOWN.into()),
        _ => Err(format!("TMDB answered {status}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_title_has_no_providers_and_a_failure_is_no_answer() {
        let body = br#"{"success":false,"status_code":34,"status_message":"The resource you requested could not be found."}"#;
        let raw = read(404, body).unwrap();
        assert!(raw.results.is_empty());
        assert!(crate::offers::answer(&raw, "FR", &crate::offers::kinds("flatrate,buy")).offers.is_empty());
        assert_eq!(read(429, b"").err().as_deref(), Some(DOWN));
        assert_eq!(read(503, body).err().as_deref(), Some(DOWN));
    }
}
