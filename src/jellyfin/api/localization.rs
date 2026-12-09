//! Cultures, countries, parental ratings and UI languages, from Jellyfin 12.4's embedded data, parsed once.

use std::collections::HashMap;
use std::sync::LazyLock;

use laravel::auth::RequestGuard;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use crate::config::server::Server;
use crate::jellyfin::api::dashboard;
use crate::jellyfin::auth::DeviceTokens;
use crate::models::User;

/// The server's `MetadataCountryCode`, which picks the parental rating system.
pub const COUNTRY_KEY: &str = "jellyfin:country";

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Culture {
    name: String,
    display_name: String,
    #[serde(rename = "TwoLetterISOLanguageName")]
    two_letter: String,
    #[serde(rename = "ThreeLetterISOLanguageName")]
    three_letter: String,
    #[serde(rename = "ThreeLetterISOLanguageNames")]
    three_letters: Vec<String>,
}

#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Country {
    name: String,
    display_name: String,
    #[serde(rename = "TwoLetterISORegionName")]
    two_letter: String,
    #[serde(rename = "ThreeLetterISORegionName")]
    three_letter: String,
}

#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct LocalizationOption {
    name: String,
    value: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Score {
    score: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    sub_score: Option<i32>,
}

impl Score {
    /// The score and sub-score, a missing sub-score counting as 0 as Jellyfin compares them.
    pub fn parts(self) -> (i32, i32) {
        (self.score, self.sub_score.unwrap_or(0))
    }
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ParentalRating {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rating_score: Option<Score>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct System {
    country_code: String,
    ratings: Option<Vec<Entry>>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    rating_strings: Vec<String>,
    rating_score: Score,
}

/// `iso6392.txt` lines are `three-T|three-B|two|English name|French name`.
static CULTURES: LazyLock<Vec<Culture>> = LazyLock::new(|| {
    let mut seen = std::collections::HashSet::new();
    let mut out: Vec<Culture> = include_str!("../../../resources/jellyfin/localization/iso6392.txt")
        .lines()
        .filter(|l| !l.trim().is_empty())
        .filter_map(|line| {
            let p: Vec<&str> = line.split('|').collect();
            if p.len() != 5 || p[3].trim().is_empty() {
                return None;
            }
            let name = p[3];
            let threes: Vec<String> = if p[1].trim().is_empty() { vec![p[0].into()] } else { vec![p[0].into(), p[1].into()] };
            Some(Culture {
                name: if p[2].contains('-') { p[2].into() } else { name.into() },
                display_name: name.into(),
                two_letter: p[2].into(),
                three_letter: threes[0].clone(),
                three_letters: threes,
            })
        })
        .filter(|c| seen.insert(c.display_name.to_lowercase()))
        .collect();
    // shortcut: .NET sorts with the culture's collation; case-insensitive order is the same for these English names.
    out.sort_by_key(|c| c.display_name.to_lowercase());
    out
});

static COUNTRIES: LazyLock<Vec<Country>> = LazyLock::new(|| serde_json::from_str(include_str!("../../../resources/jellyfin/localization/countries.json")).expect("valid countries"));

static OPTIONS: LazyLock<Vec<LocalizationOption>> = LazyLock::new(|| serde_json::from_str(include_str!("../../../resources/jellyfin/localization/options.json")).expect("valid options"));

macro_rules! ratings {
    ($($file:literal),* $(,)?) => {
        [$(include_str!(concat!("../../../resources/jellyfin/localization/ratings/", $file, ".json"))),*]
    };
}

const SYSTEMS: [&str; 45] = ratings![
    "0-prefer", "ar", "au", "be", "bg", "br", "ca", "cl", "co", "cz", "de", "dk", "es", "fi", "fr", "gb", "gr", "hu", "id", "ie", "in", "it", "jp", "kr", "kz",
    "lt", "mx", "nl", "no", "nz", "ph", "pl", "pt", "ro", "ru", "se", "sg", "sk", "th", "tr", "tw", "ua", "uk", "us", "za",
];

/// Ratings by lower-cased country code, each with Jellyfin's generic ratings added and sorted by score.
static RATINGS: LazyLock<HashMap<String, Vec<ParentalRating>>> = LazyLock::new(|| {
    SYSTEMS
        .iter()
        .map(|text| serde_json::from_str::<System>(text).expect("valid rating system"))
        .filter_map(|s| Some((s.country_code.to_lowercase(), completed(s.ratings?))))
        .collect()
});

/// Ratings of a country without a system: only the generic ones.
static GENERIC: LazyLock<Vec<ParentalRating>> = LazyLock::new(|| completed(Vec::new()));

/// A rating string's score; a later entry with the same string (any case) replaces the score, not the position.
fn completed(entries: Vec<Entry>) -> Vec<ParentalRating> {
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<ParentalRating> = Vec::new();
    for entry in entries {
        for name in entry.rating_strings {
            let rating = ParentalRating { value: Some(entry.rating_score.score), rating_score: Some(entry.rating_score), name: name.clone() };
            match at.get(&name.to_lowercase()) {
                Some(&i) => (out[i].value, out[i].rating_score) = (rating.value, rating.rating_score),
                None => {
                    at.insert(name.to_lowercase(), out.len());
                    out.push(rating);
                }
            }
        }
    }
    // Jellyfin never finds a null score here, so "Unrated" is always added.
    out.push(ParentalRating { name: "Unrated".into(), value: None, rating_score: None });
    let has = |out: &[ParentalRating], f: &dyn Fn(i32) -> bool| out.iter().any(|r| r.rating_score.is_some_and(|s| f(s.score)));
    for (name, score) in [("Approved", 0), ("10", 10), ("13", 13), ("14", 14)] {
        if !has(&out, &|s| s == score) {
            out.push(generic(name, score));
        }
    }
    if !has(&out, &|s| s >= 21) {
        out.push(generic("21", 21));
    }
    for (name, score) in [("XXX", 1000), ("Banned", 1001)] {
        if !has(&out, &|s| s == score) {
            out.push(generic(name, score));
        }
    }
    out.sort_by_key(|r| r.rating_score);
    out
}

fn generic(name: &str, score: i32) -> ParentalRating {
    ParentalRating { name: name.into(), value: Some(score), rating_score: Some(Score { score, sub_score: None }) }
}

/// Open during the first-run wizard, then to any signed-in user, as Jellyfin's `FirstTimeSetupOrDefault`.
async fn open(request: &Request) -> laravel::Result<()> {
    if User::query().count().await? == 0 || DeviceTokens.user(request).await?.is_some() {
        return Ok(());
    }
    Err(laravel::abort(401))
}

/// Kept in process memory until the system section is saved.
async fn country() -> laravel::Result<String> {
    laravel::cache::store("memory")?
        .remember(COUNTRY_KEY, 1.days(), || async {
            let system = dashboard::section("system", laravel::config().section::<Server>()).await?;
            Ok(system["MetadataCountryCode"].as_str().unwrap_or("US").to_lowercase())
        })
        .await
}

/// The editor's ratings (of the server's country), countries and cultures.
pub async fn lists() -> laravel::Result<(&'static Vec<ParentalRating>, &'static Vec<Country>, &'static Vec<Culture>)> {
    Ok((RATINGS.get(&country().await?).unwrap_or(&GENERIC), &COUNTRIES, &CULTURES))
}

/// `GET /Localization/Cultures`
pub async fn cultures(request: Request) -> laravel::Result<Json<&'static Vec<Culture>>> {
    open(&request).await?;
    Ok(Json(&CULTURES))
}

/// `GET /Localization/Countries`
pub async fn countries(request: Request) -> laravel::Result<Json<&'static Vec<Country>>> {
    open(&request).await?;
    Ok(Json(&COUNTRIES))
}

/// `GET /Localization/ParentalRatings`
pub async fn parental_ratings(request: Request) -> laravel::Result<Json<&'static Vec<ParentalRating>>> {
    open(&request).await?;
    Ok(Json(RATINGS.get(&country().await?).unwrap_or(&GENERIC)))
}

/// `GET /Localization/Options`
pub async fn options(request: Request) -> laravel::Result<Json<&'static Vec<LocalizationOption>>> {
    open(&request).await?;
    Ok(Json(&OPTIONS))
}

/// Each system's rating strings, lower-cased, in Jellyfin's load order; unlike `RATINGS`, without the generic ratings.
static SCORES: LazyLock<Vec<(String, HashMap<String, Score>)>> = LazyLock::new(|| {
    SYSTEMS
        .iter()
        .map(|text| serde_json::from_str::<System>(text).expect("valid rating system"))
        .filter_map(|s| {
            let map = s.ratings?.into_iter().flat_map(|e| e.rating_strings.into_iter().map(move |r| (r.to_lowercase(), e.rating_score))).collect();
            Some((s.country_code, map))
        })
        .collect()
});

fn system(code: &str) -> Option<&'static HashMap<String, Score>> {
    SCORES.iter().find(|(c, _)| c.eq_ignore_ascii_case(code)).map(|(_, m)| m)
}

fn unrated(rating: &str) -> bool {
    ["n/a", "unrated", "not rated", "nr"].iter().any(|u| u.eq_ignore_ascii_case(rating.trim()))
}

/// A leading '-' marks a minimum age, a trailing '+' an age and over.
fn numeric(rating: &str) -> Option<Score> {
    rating.trim_start_matches('-').trim_end_matches('+').parse().ok().map(|score| Score { score, sub_score: None })
}

/// The score of a rating string as Jellyfin 12.4's `GetRatingScore`: `None` when unrated or unknown.
pub fn rating_score(rating: &str, country: &str) -> Option<Score> {
    if rating.is_empty() || unrated(rating) {
        return None;
    }
    if let Some(score) = single_score(rating, country) {
        return Some(score);
    }
    let parts: Vec<&str> = rating.split('/').map(str::trim).filter(|p| !p.is_empty()).collect();
    if parts.len() == 1 {
        return None;
    }
    parts.into_iter().filter(|p| !unrated(p)).find_map(|p| single_score(p, country))
}

fn single_score(rating: &str, country: &str) -> Option<Score> {
    if let Some(score) = numeric(rating) {
        return Some(score);
    }
    // Lowered first: lowering may change byte lengths, so offsets found in it do not fit the original.
    let mut rating = rating.to_lowercase();
    for prefix in ["rated :", "rated:", "rated "] {
        while let Some(at) = rating.find(prefix) {
            rating.replace_range(at..at + prefix.len(), "");
        }
    }
    let rating = rating.trim().to_owned();
    if let Some(dict) = system(country) {
        if let Some(score) = dict.get(&rating) {
            return Some(*score);
        }
        let rest = rating.strip_prefix(&country.to_lowercase()).filter(|r| r.starts_with('-') || r.starts_with(':'));
        if let Some(score) = rest.and_then(|r| dict.get(r[1..].trim())) {
            return Some(*score);
        }
    }
    if let Some(score) = system("us").and_then(|d| d.get(&rating)).or_else(|| SCORES.iter().find_map(|(_, d)| d.get(&rating))) {
        return Some(*score);
    }
    if rating.contains('/') {
        return None;
    }
    by_separator(&rating, ':', country).or_else(|| by_separator(&rating, '-', country)).flatten()
}

/// `Some(score)` when the part before `separator` names a country or language; `None` when it is absent.
fn by_separator(rating: &str, separator: char, country: &str) -> Option<Option<Score>> {
    let (left, right) = rating.split_once(separator)?;
    let (left, right) = (left.trim(), right.trim());
    if right.is_empty() {
        return None;
    }
    let code = if system(left).is_some() {
        Some(left.to_string())
    } else {
        CULTURES.iter().find(|c| [&c.name, &c.display_name, &c.two_letter, &c.three_letter].iter().any(|v| v.eq_ignore_ascii_case(left))).map(|c| c.two_letter.clone())
    };
    match code.as_deref().and_then(system) {
        Some(dict) => Some(dict.get(right).copied().or_else(|| numeric(right))),
        None => Some(rating_score(right, code.as_deref().unwrap_or(country))),
    }
}

/// The two-letter ISO 639-1 code of a language given as ISO 639-2 (T or B), its name or its two letters.
pub fn two_letter(code: &str) -> Option<String> {
    let code = code.trim();
    CULTURES.iter().find(|c| !c.two_letter.is_empty() && ([&c.name, &c.display_name, &c.two_letter].into_iter().chain(&c.three_letters)).any(|v| v.eq_ignore_ascii_case(code))).map(|c| c.two_letter.clone())
}

/// The server's rating country, as `MetadataCountryCode`.
pub async fn rating_country() -> laravel::Result<String> {
    country().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ratings_score_as_jellyfin() {
        let s = |r: &str| rating_score(r, "us").map(|s| s.score);
        assert_eq!(s("PG-13"), Some(13));
        assert_eq!(s("Rated R"), Some(17));
        assert_eq!(s("-12"), Some(12));
        assert_eq!(s("18+"), Some(18));
        assert_eq!(s("NR"), None);
        assert_eq!(s("de-fsk-18"), Some(18));
        assert_eq!(s("FR:-16"), Some(16));
        assert_eq!(s("nonsense"), None);
        // As Jellyfin scored every rating of the reference library.
        for (rating, expected) in [("10", Some((10, 0))), ("12", Some((12, 0))), ("16", Some((16, 0))), ("6+", Some((6, 0))), ("FR-10", Some((10, 0))), ("FR-12", Some((12, 0))), ("FR-16", Some((16, 0))), ("FR-18", Some((18, 0))), ("FR-NR", None), ("FR-TP", Some((0, 0))), ("FR-U", Some((0, 0))), ("G", Some((0, 0))), ("NR", None), ("PG", Some((10, 0))), ("PG-13", Some((13, 0))), ("R", Some((17, 0))), ("TV-14", Some((14, 0))), ("TV-G", Some((0, 0))), ("TV-MA", Some((17, 1))), ("TV-PG", Some((10, 0))), ("TV-Y", Some((0, 0))), ("TV-Y7", Some((7, 0)))] {
            assert_eq!(rating_score(rating, "us").map(Score::parts), expected, "{rating}");
        }
    }
}
