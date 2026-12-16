//! TMDB's watch providers of a movie or series, for every country at once, kept for a day.

use std::collections::HashMap;

use larafin_sdk::{Request, cached_json, host};
use serde::{Deserialize, Serialize};

const TTL: u32 = 24 * 3600;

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

fn ask(kind: &str, id: &str, key: &str) -> Result<Raw, String> {
    let bearer = key.len() > 40;
    let query = if bearer { String::new() } else { format!("?api_key={key}") };
    let mut request = Request::get(&format!("https://api.themoviedb.org/3/{kind}/{id}/watch/providers{query}")).with_header("accept", "application/json");
    if bearer {
        request = request.with_header("authorization", &format!("Bearer {key}"));
    }
    let answer = host::fetch(&request).map_err(|e| e.replace(key, "***"))?;
    if answer.status == 401 {
        return Err(REFUSED.into());
    }
    answer.parse().map_err(|e| e.replace(key, "***"))
}
