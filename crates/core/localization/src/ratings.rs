use std::collections::HashMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::score::Score;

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
struct System {
    country_code: String,
    ratings: Option<Vec<Entry>>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Entry {
    rating_strings: Vec<String>,
    rating_score: Score,
}

macro_rules! ratings {
    ($($file:literal),* $(,)?) => {
        [$(include_str!(concat!("../../../../resources/jellyfin/localization/ratings/", $file, ".json"))),*]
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

/// Each system's rating strings, lower-cased, in Jellyfin's load order; unlike `RATINGS`, without the generic ratings.
pub(crate) static SCORES: LazyLock<Vec<(String, HashMap<String, Score>)>> = LazyLock::new(|| {
    SYSTEMS
        .iter()
        .map(|text| serde_json::from_str::<System>(text).expect("valid rating system"))
        .filter_map(|s| {
            let map = s.ratings?.into_iter().flat_map(|e| e.rating_strings.into_iter().map(move |r| (r.to_lowercase(), e.rating_score))).collect();
            Some((s.country_code, map))
        })
        .collect()
});

pub(crate) fn system(code: &str) -> Option<&'static HashMap<String, Score>> {
    SCORES.iter().find(|(c, _)| c.eq_ignore_ascii_case(code)).map(|(_, m)| m)
}

/// The ratings of a country, by its lower-cased code; a country without a system gets only the generic ones.
pub fn ratings(country: &str) -> &'static Vec<ParentalRating> {
    RATINGS.get(country).unwrap_or(&GENERIC)
}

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

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(names: &[&str], score: i32) -> Entry {
        Entry { rating_strings: names.iter().map(|n| n.to_string()).collect(), rating_score: Score { score, sub_score: None } }
    }

    #[test]
    fn ratings_are_sorted_by_score() {
        assert!(ratings("us").windows(2).all(|w| w[0].rating_score <= w[1].rating_score));
    }

    #[test]
    fn a_country_has_its_own_ratings() {
        assert!(ratings("us").iter().any(|r| r.name == "PG-13"));
    }

    #[test]
    fn a_country_without_a_system_gets_only_the_generic_ratings() {
        let names: Vec<&str> = ratings("zz").iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["Unrated", "Approved", "10", "13", "14", "21", "XXX", "Banned"]);
    }

    #[test]
    fn unrated_is_always_listed_without_a_score() {
        let unrated = ratings("us").iter().find(|r| r.name == "Unrated").expect("Unrated listed");
        assert!(unrated.value.is_none() && unrated.rating_score.is_none());
    }

    #[test]
    fn a_rating_string_differing_only_by_case_replaces_the_score() {
        let out = completed(vec![entry(&["X"], 5), entry(&["x"], 7)]);
        let matches: Vec<&ParentalRating> = out.iter().filter(|r| r.name.eq_ignore_ascii_case("x")).collect();
        assert_eq!(matches.len(), 1);
        assert_eq!(matches[0].value, Some(7));
        assert_eq!(matches[0].name, "X");
    }

    #[test]
    fn generic_age_21_is_not_added_over_an_adult_score() {
        let out = completed(vec![entry(&["Adult"], 21)]);
        assert!(!out.iter().any(|r| r.name == "21"));
    }

    #[test]
    fn generic_age_21_is_added_without_an_adult_score() {
        let out = completed(vec![entry(&["Teen"], 16)]);
        assert!(out.iter().any(|r| r.name == "21" && r.value == Some(21)));
    }

    #[test]
    fn generic_ratings_are_not_added_over_an_existing_score() {
        let out = completed(vec![entry(&["Ten"], 10)]);
        assert_eq!(out.iter().filter(|r| r.rating_score.is_some_and(|s| s.score == 10)).count(), 1);
    }
}
