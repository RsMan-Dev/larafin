use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct LocalizationOption {
    name: String,
    value: String,
}

static OPTIONS: LazyLock<Vec<LocalizationOption>> = LazyLock::new(|| serde_json::from_str(include_str!("../../../../resources/jellyfin/localization/options.json")).expect("valid options"));

pub fn options() -> &'static Vec<LocalizationOption> {
    &OPTIONS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_are_loaded() {
        assert!(!options().is_empty());
    }

    #[test]
    fn every_option_has_a_value() {
        assert!(options().iter().all(|o| !o.value.is_empty()));
    }
}
