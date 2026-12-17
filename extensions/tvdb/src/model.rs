//! The parts of TheTVDB's v4 answers that larafin reads, and the fields and images they give.

use std::collections::HashMap;

use larafin_sdk::RemoteImage;
use serde::Deserialize;
use serde_json::{Value, json};

const ARTWORKS: &str = "https://artworks.thetvdb.com/";
/// Fallback artwork type ids for a series, used only when `/artwork/types` cannot be read.
pub const SERIES_ART: &[(i64, &str)] = &[(1, "Banner"), (2, "Primary"), (3, "Backdrop"), (23, "Logo")];
const LANGUAGES: &[(&str, &str)] = &[
    ("de", "deu"),
    ("en", "eng"),
    ("es", "spa"),
    ("fr", "fra"),
    ("it", "ita"),
    ("ja", "jpn"),
    ("ko", "kor"),
    ("nl", "nld"),
    ("pl", "pol"),
    ("pt", "por"),
    ("ru", "rus"),
    ("tr", "tur"),
    ("zh", "zho"),
];

/// What larafin sends a hook of an item: its names, numbers and provider ids.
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
pub struct Envelope<T> {
    pub data: T,
}

#[derive(Deserialize)]
pub struct Login {
    pub token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Series {
    pub name: String,
    pub overview: Option<String>,
    pub translations: Option<Translations>,
    pub year: Option<String>,
    #[serde(default)]
    pub genres: Vec<Named>,
    pub original_network: Option<Named>,
    #[serde(default)]
    pub content_ratings: Vec<Rating>,
    #[serde(default)]
    pub seasons: Vec<SeasonRecord>,
    #[serde(default)]
    pub artworks: Vec<Artwork>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Season {
    pub overview: Option<String>,
    pub image: Option<String>,
    pub translations: Option<Translations>,
}

#[derive(Deserialize)]
pub struct Episode {
    pub overview: Option<String>,
    pub image: Option<String>,
    pub aired: Option<String>,
    pub translations: Option<Translations>,
}

/// An object with `overviewTranslations` (series, episodes), or a list of translations (seasons, per the swagger).
#[derive(Deserialize)]
#[serde(untagged)]
pub enum Translations {
    Object {
        #[serde(rename = "overviewTranslations", default)]
        overview_translations: Vec<Translation>,
    },
    List(Vec<Translation>),
}

impl Translations {
    fn items(&self) -> &[Translation] {
        match self {
            Translations::Object { overview_translations } => overview_translations,
            Translations::List(list) => list,
        }
    }
}

#[derive(Deserialize)]
pub struct Translation {
    language: Option<String>,
    overview: Option<String>,
}

#[derive(Deserialize)]
pub struct Named {
    #[serde(default)]
    pub name: String,
}

#[derive(Deserialize)]
pub struct Rating {
    #[serde(default)]
    country: String,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
pub struct SeasonRecord {
    pub id: u64,
    pub number: i64,
    #[serde(rename = "type")]
    kind: Option<SeasonType>,
}

#[derive(Deserialize)]
struct SeasonType {
    #[serde(rename = "type", default)]
    kind: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Artwork {
    image: String,
    #[serde(rename = "type")]
    kind: i64,
    language: Option<String>,
    score: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtworkType {
    pub id: i64,
    #[serde(default)]
    pub record_type: String,
    pub slug: Option<String>,
}

#[derive(Deserialize)]
pub struct EpisodesData {
    #[serde(default)]
    pub episodes: Vec<EpisodeRecord>,
}

#[derive(Deserialize)]
pub struct EpisodeRecord {
    pub id: u64,
}

#[derive(Deserialize)]
pub struct RemoteHit {
    pub series: Option<IdOnly>,
}

#[derive(Deserialize)]
pub struct IdOnly {
    pub id: u64,
}

#[derive(Deserialize)]
pub struct Hit {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub tvdb_id: Value,
}

pub fn id_of(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

/// Names compared without case, spaces or punctuation: `Mr. Robot` is `mrrobot`.
pub fn normalize(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// A two-letter code as TheTVDB's three-letter one; other codes as they are, in lower case.
pub fn iso3(code: &str) -> String {
    let code = code.trim().to_lowercase();
    match LANGUAGES.iter().find(|(two, _)| *two == code) {
        Some((_, three)) => three.to_string(),
        None => code,
    }
}

pub fn season_id(series: &Series, number: i64) -> Option<u64> {
    series.seasons.iter().find(|season| season.number == number && season.kind.as_ref().is_some_and(|kind| kind.kind == "official")).map(|season| season.id)
}

pub fn series_fields(series: &Series, id: u64, language: &str, country: &str) -> Value {
    fields(json!({
        "Overview": text(series.translations.as_ref(), series.overview.as_deref(), language),
        "OriginalTitle": non_empty(Some(series.name.as_str())),
        "ProductionYear": series.year.as_deref().and_then(year),
        "Genres": series.genres.iter().map(|genre| genre.name.as_str()).filter(|name| !name.is_empty()).collect::<Vec<_>>(),
        "Studios": series.original_network.as_ref().and_then(|network| non_empty(Some(network.name.as_str()))).map(|name| json!([{ "Name": name }])),
        "OfficialRating": rating(&series.content_ratings, country),
        "ProviderIds": { "Tvdb": id.to_string() },
    }))
}

/// The series artwork types of TheTVDB's list, as (id, larafin kind), by slug.
pub fn series_art(types: &[ArtworkType]) -> Vec<(i64, &'static str)> {
    types
        .iter()
        .filter(|art| art.record_type == "series")
        .filter_map(|art| {
            let kind = match art.slug.as_deref() {
                Some("poster") => "Primary",
                Some("background") => "Backdrop",
                Some("banner") => "Banner",
                Some("clearlogo") => "Logo",
                _ => return None,
            };
            Some((art.id, kind))
        })
        .collect()
}

pub fn season_fields(season: &Season, id: u64, language: &str) -> Value {
    fields(json!({
        "Overview": text(season.translations.as_ref(), season.overview.as_deref(), language),
        "ProviderIds": { "Tvdb": id.to_string() },
    }))
}

pub fn episode_fields(episode: &Episode, id: u64, language: &str) -> Value {
    fields(json!({
        "Overview": text(episode.translations.as_ref(), episode.overview.as_deref(), language),
        "ProductionYear": episode.aired.as_deref().and_then(year),
        "ProviderIds": { "Tvdb": id.to_string() },
    }))
}

/// The series' images of the kinds in `table`: per kind the best artwork, in the language first, then without one.
pub fn images(artworks: &[Artwork], table: &[(i64, &str)], language: &str) -> Vec<RemoteImage> {
    table
        .iter()
        .filter_map(|&(type_id, kind)| {
            let best = artworks.iter().filter(|art| art.kind == type_id).min_by(|a, b| {
                rank(a.language.as_deref(), language).cmp(&rank(b.language.as_deref(), language)).then(b.score.unwrap_or(0.0).total_cmp(&a.score.unwrap_or(0.0)))
            })?;
            Some(RemoteImage { kind: kind.into(), url: url(&best.image)?, language: non_empty(best.language.as_deref()), width: None, height: None })
        })
        .collect()
}

pub fn single(kind: &str, image: Option<&str>) -> Vec<RemoteImage> {
    image.and_then(url).map(|url| RemoteImage { kind: kind.into(), url, language: None, width: None, height: None }).into_iter().collect()
}

/// The overview in `language`, then in English, then the base one; TheTVDB's images stay on its own host.
fn text(translations: Option<&Translations>, base: Option<&str>, language: &str) -> Option<String> {
    let translations = translations.map_or(&[][..], Translations::items);
    [language, "eng"]
        .into_iter()
        .find_map(|wanted| translations.iter().find(|t| t.language.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(wanted))).and_then(|t| non_empty(t.overview.as_deref())))
        .or_else(|| non_empty(base))
}

fn rating(ratings: &[Rating], country: &str) -> Option<String> {
    ratings.iter().find(|rating| rating.country.eq_ignore_ascii_case(country)).and_then(|rating| non_empty(Some(rating.name.as_str())))
}

fn rank(language: Option<&str>, wanted: &str) -> u8 {
    match language {
        Some(lang) if lang.eq_ignore_ascii_case(wanted) => 0,
        None | Some("") => 1,
        Some(_) => 2,
    }
}

fn url(image: &str) -> Option<String> {
    let url = if image.starts_with('/') { format!("https://artworks.thetvdb.com{image}") } else { image.to_owned() };
    url.starts_with(ARTWORKS).then_some(url)
}

fn non_empty(text: Option<&str>) -> Option<String> {
    text.map(str::trim).filter(|text| !text.is_empty()).map(str::to_owned)
}

/// The year at the start of a date or of a year.
fn year(text: &str) -> Option<i64> {
    text.get(..4)?.parse().ok()
}

/// Drops the null fields and the empty lists, so that a refresh keeps what TheTVDB does not know.
fn fields(mut value: Value) -> Value {
    if let Some(map) = value.as_object_mut() {
        map.retain(|_, field| !field.is_null() && field.as_array().is_none_or(|list| !list.is_empty()));
    }
    value
}
#[cfg(test)]
mod tests;
