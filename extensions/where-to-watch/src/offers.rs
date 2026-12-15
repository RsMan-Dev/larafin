//! The offers of a title in one country, from the watch providers, without I/O.

use std::collections::HashSet;

use serde::Serialize;

use crate::tmdb::{Provider, Raw};

pub const KINDS: [&str; 5] = ["flatrate", "free", "ads", "rent", "buy"];
const LOGOS: &str = "https://image.tmdb.org/t/p/w92";

#[derive(Serialize, Debug, PartialEq)]
pub struct Offer {
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub logo: Option<String>,
    pub priority: u32,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Answer {
    pub link: Option<String>,
    pub offers: Vec<Offer>,
}

/// The administrator's country when set, else the browser's, else US.
pub fn region(query: Option<&str>, setting: &str) -> String {
    let valid = |r: &String| r.len() == 2 && r.bytes().all(|b| b.is_ascii_uppercase());
    [Some(setting), query].into_iter().flatten().map(|r| r.trim().to_ascii_uppercase()).find(valid).unwrap_or_else(|| "US".into())
}

/// The offer types the setting names, in its order, without repeats or unknown names.
pub fn kinds(setting: &str) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for name in setting.split(',').map(|s| s.trim().to_ascii_lowercase()) {
        let Some(kind) = KINDS.iter().copied().find(|k| *k == name) else { continue };
        if !out.contains(&kind) {
            out.push(kind);
        }
    }
    out
}

/// The link and the offers of the given types; in each type, by priority, one per service name.
pub fn answer(raw: &Raw, region: &str, kinds: &[&str]) -> Answer {
    let Some(country) = raw.results.get(region) else { return Answer { link: None, offers: Vec::new() } };
    let offers = kinds
        .iter()
        .flat_map(|kind| {
            let mut list: Vec<&Provider> = country.list(kind).iter().collect();
            list.sort_by_key(|p| p.display_priority);
            let mut seen = HashSet::new();
            list.into_iter().filter(move |p| seen.insert(p.provider_name.clone())).map(move |p| Offer {
                kind: kind.to_string(),
                name: p.provider_name.clone(),
                logo: p.logo_path.as_ref().map(|path| format!("{LOGOS}{path}")),
                priority: p.display_priority,
            })
        })
        .collect();
    Answer { link: country.link.clone(), offers }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn raw() -> Raw {
        serde_json::from_value(json!({
            "id": 1,
            "results": {
                "FR": {
                    "link": "https://www.themoviedb.org/movie/1/watch?locale=FR",
                    "flatrate": [
                        { "provider_name": "Netflix", "logo_path": "/n.jpg", "display_priority": 2 },
                        { "provider_name": "Canal", "logo_path": null, "display_priority": 1 },
                        { "provider_name": "Netflix", "logo_path": "/dup.jpg", "display_priority": 0 }
                    ],
                    "rent": [{ "provider_name": "Apple", "logo_path": "/a.jpg", "display_priority": 5 }],
                    "buy": [{ "provider_name": "Apple", "logo_path": "/a.jpg", "display_priority": 3 }]
                },
                "US": { "flatrate": [{ "provider_name": "Hulu", "logo_path": "/h.jpg", "display_priority": 1 }] }
            }
        }))
        .unwrap()
    }

    fn offer(kind: &str, name: &str, logo: Option<&str>, priority: u32) -> Offer {
        Offer { kind: kind.into(), name: name.into(), logo: logo.map(|l| format!("{LOGOS}{l}")), priority }
    }

    #[test]
    fn kinds_keep_the_setting_order_and_drop_the_rest() {
        assert_eq!(kinds(" buy, flatrate ,FREE,bogus,buy"), vec!["buy", "flatrate", "free"]);
        assert!(kinds("").is_empty());
    }

    #[test]
    fn region_is_the_setting_else_the_query_else_us() {
        assert_eq!(region(Some("de"), "FR"), "FR");
        assert_eq!(region(Some("de"), ""), "DE");
        assert_eq!(region(Some("F1"), "fr"), "FR");
        assert_eq!(region(Some("FRA"), ""), "US");
        assert_eq!(region(None, "x"), "US");
    }

    #[test]
    fn offers_are_filtered_sorted_and_named_once_per_type() {
        let got = answer(&raw(), "FR", &["flatrate", "rent", "buy"]);
        assert_eq!(got.link.as_deref(), Some("https://www.themoviedb.org/movie/1/watch?locale=FR"));
        assert_eq!(
            got.offers,
            vec![
                offer("flatrate", "Netflix", Some("/dup.jpg"), 0),
                offer("flatrate", "Canal", None, 1),
                offer("rent", "Apple", Some("/a.jpg"), 5),
                offer("buy", "Apple", Some("/a.jpg"), 3),
            ]
        );
    }

    #[test]
    fn unknown_country_has_no_link_and_no_offer() {
        let got = answer(&raw(), "DE", &["flatrate"]);
        assert_eq!(got, Answer { link: None, offers: Vec::new() });
    }
}
