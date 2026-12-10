//! The dashboard's sort rules (`SortRemoveWords`, `SortRemoveCharacters`, `SortReplaceCharacters`), which Jellyfin
//! applies to every sort name it computes.

use std::sync::{Arc, RwLock};

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Sorting {
    pub sort_remove_words: Vec<String>,
    pub sort_remove_characters: Vec<String>,
    pub sort_replace_characters: Vec<String>,
}

impl Default for Sorting {
    fn default() -> Self {
        let list = |items: &[&str]| items.iter().map(|s| (*s).to_owned()).collect();
        Self { sort_remove_words: list(&["the", "a", "an"]), sort_remove_characters: list(&[",", "&", "-", "{", "}", "'"]), sort_replace_characters: list(&[".", "+", "%"]) }
    }
}

static RULES: RwLock<Option<Arc<Sorting>>> = RwLock::new(None);

/// The rules as saved, read once until the system section is saved again.
pub fn rules() -> Arc<Sorting> {
    if let Some(rules) = RULES.read().unwrap_or_else(|e| e.into_inner()).clone() {
        return rules;
    }
    let rules: Arc<Sorting> = Arc::new(serde_json::from_value(crate::jellyfin::access::saved("system").as_ref().clone()).unwrap_or_default());
    *RULES.write().unwrap_or_else(|e| e.into_inner()) = Some(rules.clone());
    rules
}

pub fn forget() {
    *RULES.write().unwrap_or_else(|e| e.into_inner()) = None;
}
