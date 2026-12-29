use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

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

static COUNTRIES: LazyLock<Vec<Country>> = LazyLock::new(|| serde_json::from_str(include_str!("../../../../resources/jellyfin/localization/countries.json")).expect("valid countries"));

pub fn countries() -> &'static Vec<Country> {
    &COUNTRIES
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countries_include_the_united_states() {
        assert!(countries().iter().any(|c| c.two_letter == "US"));
    }

    #[test]
    fn countries_have_three_letter_codes() {
        assert!(countries().iter().all(|c| c.three_letter.len() == 3));
    }
}
