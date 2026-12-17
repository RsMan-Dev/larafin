//! The parts of TVmaze's answers that larafin reads, and the fields they give.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// What larafin sends a hook of an item: its name, numbers and provider ids.
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Brief {
    #[serde(rename = "Type")]
    pub kind: String,
    pub name: String,
    pub production_year: Option<i64>,
    pub parent_index_number: Option<i64>,
    pub index_number: Option<i64>,
    #[serde(default)]
    pub provider_ids: HashMap<String, String>,
    #[serde(default)]
    pub series_provider_ids: HashMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Show {
    pub id: u64,
    #[serde(default)]
    pub genres: Vec<String>,
    pub status: Option<String>,
    pub premiered: Option<String>,
    pub ended: Option<String>,
    pub rating: Option<Rating>,
    pub network: Option<Named>,
    pub web_channel: Option<Named>,
    pub summary: Option<String>,
    #[serde(default)]
    pub externals: Externals,
}

#[derive(Default, Deserialize)]
pub struct Externals {
    pub imdb: Option<String>,
    pub thetvdb: Option<u64>,
}

#[derive(Deserialize)]
pub struct Named {
    pub name: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct Rating {
    pub average: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Season {
    pub number: Option<i64>,
    pub summary: Option<String>,
    pub premiere_date: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct Episode {
    pub season: Option<i64>,
    pub number: Option<i64>,
    pub name: Option<String>,
    pub summary: Option<String>,
    pub airdate: Option<String>,
    pub rating: Option<Rating>,
}

/// A way to find a series from what larafin knows of it, tried in this order.
#[derive(Debug, PartialEq)]
pub enum Lookup {
    Imdb(String),
    Tvdb(String),
    Search(String, i64),
}

pub fn lookups(ids: &HashMap<String, String>, name: &str, year: Option<i64>) -> Vec<Lookup> {
    let mut found = Vec::new();
    found.extend(ids.get("Imdb").filter(|id| !id.is_empty()).map(|id| Lookup::Imdb(id.clone())));
    found.extend(ids.get("Tvdb").filter(|id| !id.is_empty()).map(|id| Lookup::Tvdb(id.clone())));
    found.extend(year.filter(|_| !name.is_empty()).map(|year| Lookup::Search(name.to_owned(), year)));
    found
}

/// A search by name is kept only when the series premiered in the year of the item.
pub fn same_year(show: &Show, year: i64) -> bool {
    show.premiered.as_deref().and_then(year_of) == Some(year)
}

pub fn series_fields(show: &Show) -> Value {
    let studio = show.network.as_ref().or(show.web_channel.as_ref()).and_then(|named| named.name.clone());
    fields(json!({
        "Overview": show.summary.as_deref().and_then(plain),
        "Genres": show.genres,
        "CommunityRating": show.rating.as_ref().and_then(|rating| rating.average),
        "Status": show.status.as_deref().and_then(status),
        "PremiereDate": show.premiered,
        "EndDate": show.ended,
        "Studios": studio.map(|name| json!([{ "Name": name }])),
        "ProviderIds": { "Tvmaze": show.id.to_string(), "Imdb": show.externals.imdb, "Tvdb": show.externals.thetvdb.map(|id| id.to_string()) },
    }))
}

pub fn season_fields(season: &Season) -> Value {
    fields(json!({
        "Overview": season.summary.as_deref().and_then(plain),
        "PremiereDate": season.premiere_date,
    }))
}

pub fn episode_fields(episode: &Episode) -> Value {
    fields(json!({
        "Name": episode.name,
        "Overview": episode.summary.as_deref().and_then(plain),
        "PremiereDate": episode.airdate,
        "CommunityRating": episode.rating.as_ref().and_then(|rating| rating.average),
    }))
}

/// TVmaze's summary without its HTML tags, with the entities decoded (`&amp;` last, so `&amp;lt;` stays `&lt;`).
fn plain(summary: &str) -> Option<String> {
    let mut text = String::new();
    let mut in_tag = false;
    for c in summary.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => text.push(c),
            _ => {}
        }
    }
    let text = text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&");
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// TVmaze's status as larafin's: `Running` continues, `Ended` ends; other statuses give nothing.
fn status(status: &str) -> Option<&'static str> {
    match status {
        "Running" => Some("Continuing"),
        "Ended" => Some("Ended"),
        _ => None,
    }
}

/// The year at the start of a date.
fn year_of(date: &str) -> Option<i64> {
    date.get(..4)?.parse().ok()
}

/// Drops the null fields and the empty lists, so that a refresh keeps what TVmaze does not know.
fn fields(mut value: Value) -> Value {
    if let Some(map) = value.as_object_mut() {
        map.retain(|_, field| !field.is_null() && field.as_array().is_none_or(|list| !list.is_empty()));
    }
    value
}

#[cfg(test)]
mod tests;
