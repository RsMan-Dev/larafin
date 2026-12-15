//! TMDB's watch providers of a movie or series, for every country at once, kept for a day.

use std::collections::HashMap;

use larafin_sdk::{Request, host};
use serde::{Deserialize, Serialize};

const TTL: u64 = 24 * 3600;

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

#[derive(Serialize, Deserialize)]
struct Kept {
    at: u64,
    raw: Raw,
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
    let cache = format!("tmdb:{kind}:{id}");
    if let Some(raw) = usable(host::get(&cache), now()) {
        return Ok(raw);
    }
    let raw = ask(kind, id, key)?;
    host::set(&cache, &serde_json::to_vec(&Kept { at: now(), raw: raw.clone() }).map_err(|e| e.to_string())?);
    Ok(raw)
}

/// The kept answer, when it is stored and younger than a day.
fn usable(bytes: Option<Vec<u8>>, now: u64) -> Option<Raw> {
    let kept: Kept = serde_json::from_slice(&bytes?).ok()?;
    (now < kept.at + TTL).then_some(kept.raw)
}

fn ask(kind: &str, id: &str, key: &str) -> Result<Raw, String> {
    let bearer = key.len() > 40;
    let query = if bearer { String::new() } else { format!("?api_key={key}") };
    let mut request = Request::get(&format!("https://api.themoviedb.org/3/{kind}/{id}/watch/providers{query}")).with_header("accept", "application/json");
    if bearer {
        request = request.with_header("authorization", &format!("Bearer {key}"));
    }
    host::fetch(&request).and_then(|answer| answer.parse()).map_err(|e| e.replace(key, "***"))
}

fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kept_answer_expires_after_a_day() {
        let kept = |at: u64| Some(serde_json::to_vec(&serde_json::json!({ "at": at, "raw": { "results": {} } })).unwrap());
        assert!(usable(kept(1000), 1000 + TTL - 1).is_some());
        assert!(usable(kept(1000), 1000 + TTL).is_none());
        assert!(usable(None, 1000).is_none());
        assert!(usable(Some(b"junk".to_vec()), 1000).is_none());
    }
}
