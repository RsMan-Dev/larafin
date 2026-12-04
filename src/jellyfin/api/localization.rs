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

#[derive(Serialize)]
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

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Country {
    name: String,
    display_name: String,
    #[serde(rename = "TwoLetterISORegionName")]
    two_letter: String,
    #[serde(rename = "ThreeLetterISORegionName")]
    three_letter: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Language {
    name: String,
    value: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase")]
pub struct Score {
    score: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    sub_score: Option<i32>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Rating {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rating_score: Option<Score>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct System {
    country_code: String,
    ratings: Option<Vec<Entry>>,
}

#[derive(Deserialize)]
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
            let (name, display) = (p[3], p[3]);
            if p.len() != 5 || display.trim().is_empty() {
                return None;
            }
            let threes: Vec<String> = if p[1].trim().is_empty() { vec![p[0].into()] } else { vec![p[0].into(), p[1].into()] };
            Some(Culture {
                name: if p[2].contains('-') { p[2].into() } else { name.into() },
                display_name: display.into(),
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

static OPTIONS: LazyLock<Vec<Language>> = LazyLock::new(|| serde_json::from_str(include_str!("../../../resources/jellyfin/localization/options.json")).expect("valid options"));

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
static RATINGS: LazyLock<HashMap<String, Vec<Rating>>> = LazyLock::new(|| {
    SYSTEMS
        .iter()
        .map(|text| serde_json::from_str::<System>(text).expect("valid rating system"))
        .filter_map(|s| Some((s.country_code.to_lowercase(), completed(s.ratings?))))
        .collect()
});

/// Ratings of a country without a system: only the generic ones.
static GENERIC: LazyLock<Vec<Rating>> = LazyLock::new(|| completed(Vec::new()));

/// A rating string's score; a later entry with the same string (any case) replaces the score, not the position.
fn completed(entries: Vec<Entry>) -> Vec<Rating> {
    let mut at: HashMap<String, usize> = HashMap::new();
    let mut out: Vec<Rating> = Vec::new();
    for entry in entries {
        for name in entry.rating_strings {
            let rating = Rating { value: Some(entry.rating_score.score), rating_score: Some(entry.rating_score), name: name.clone() };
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
    out.push(Rating { name: "Unrated".into(), value: None, rating_score: None });
    let has = |out: &[Rating], f: &dyn Fn(i32) -> bool| out.iter().any(|r| r.rating_score.is_some_and(|s| f(s.score)));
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

fn generic(name: &str, score: i32) -> Rating {
    Rating { name: name.into(), value: Some(score), rating_score: Some(Score { score, sub_score: None }) }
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
pub async fn parental_ratings(request: Request) -> laravel::Result<Json<&'static Vec<Rating>>> {
    open(&request).await?;
    Ok(Json(RATINGS.get(&country().await?).unwrap_or(&GENERIC)))
}

/// `GET /Localization/Options`
pub async fn options(request: Request) -> laravel::Result<Json<&'static Vec<Language>>> {
    open(&request).await?;
    Ok(Json(&OPTIONS))
}
