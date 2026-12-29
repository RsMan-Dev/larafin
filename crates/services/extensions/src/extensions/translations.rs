//! The languages an extension ships and their texts, each `lang.<language>.yml` flattened to dotted keys.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use super::web::lang_of;

/// The languages an extension ships, and its texts: each `lang.<language>.yml` flattened to dotted keys
/// (`title`, `manifest.settings.key.label`). A file that does not parse is ignored, with a log line.
pub(crate) fn translations(dir: &Path) -> (Vec<String>, crate::host::Texts, BTreeMap<String, serde_json::Value>) {
    let mut langs = Vec::new();
    let mut texts = crate::host::Texts::new();
    let mut strings = BTreeMap::new();
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = file.file_name();
        let Some(lang) = name.to_str().and_then(lang_of) else { continue };
        langs.push(lang.to_owned());
        let parsed = std::fs::read_to_string(file.path()).map_err(|e| e.to_string()).and_then(|text| serde_yaml_ng::from_str::<serde_yaml_ng::Value>(&text).map_err(|e| e.to_string()));
        match parsed {
            Ok(value) => {
                let mut flat = HashMap::new();
                flatten("", &value, &mut flat);
                texts.insert(lang.to_owned(), flat);
                if let Ok(json) = serde_json::to_value(&value) {
                    strings.insert(lang.to_owned(), json);
                }
            }
            Err(e) => tracing::error!(file = %file.path().display(), "translation ignored: {e}"),
        }
    }
    (langs, texts, strings)
}

pub(crate) fn flatten(prefix: &str, value: &serde_yaml_ng::Value, out: &mut HashMap<String, String>) {
    match value {
        serde_yaml_ng::Value::String(text) => {
            out.insert(prefix.to_owned(), text.clone());
        }
        serde_yaml_ng::Value::Mapping(map) => {
            for (key, value) in map {
                let Some(key) = key.as_str() else { continue };
                let path = if prefix.is_empty() { key.to_owned() } else { format!("{prefix}.{key}") };
                flatten(&path, value, out);
            }
        }
        _ => {}
    }
}
