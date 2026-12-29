//! The `metadata` hook: the fields and images each extension gives an item at a refresh.

use std::time::Duration;

use serde_json::{Map, Value};

use larafin_db::Item;

use super::brief::brief_json;
use super::{failed, within};
use crate::bindings::larafin::extension::types::RemoteImage;
use crate::host::Caller;

/// A refresh asks each metadata extension for the item's fields and images.
pub(crate) const METADATA_BUDGET: Duration = Duration::from_secs(30);

/// `metadata`: the partial item JSON each extension gives at a refresh of `item`, with its id; a non-object is logged and dropped.
pub async fn item_metadata(item: &Item) -> Vec<(String, Map<String, Value>)> {
    let mut found = Vec::new();
    let providers = crate::extensions::with_hook("metadata");
    if providers.is_empty() {
        return found;
    }
    let Ok(sent) = brief_json(item).await else { return found };
    for extension in providers {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let mut hooks = server.instance(Caller::default(), Some(METADATA_BUDGET)).await?;
            hooks.call_item_metadata(&sent).await
        };
        match within(METADATA_BUDGET, answer).await {
            Ok(Ok(Some(json))) => match serde_json::from_str::<Value>(&json) {
                Ok(Value::Object(fields)) => found.push((extension.manifest.id.to_string(), fields)),
                Ok(_) => failed(&extension, "metadata", "not a JSON object"),
                Err(error) => failed(&extension, "metadata", error),
            },
            Ok(Ok(None)) => {}
            Ok(Err(error)) => failed(&extension, "metadata", error),
            Err(error) => failed(&extension, "metadata", format!("{error:#}")),
        }
    }
    found
}

/// `metadata`: the images each extension offers `item` at a refresh.
pub async fn item_images(item: &Item) -> Vec<RemoteImage> {
    let mut found = Vec::new();
    let providers = crate::extensions::with_hook("metadata");
    if providers.is_empty() {
        return found;
    }
    let Ok(sent) = brief_json(item).await else { return found };
    for extension in providers {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let mut hooks = server.instance(Caller::default(), Some(METADATA_BUDGET)).await?;
            hooks.call_item_images(&sent).await
        };
        match within(METADATA_BUDGET, answer).await {
            Ok(Ok(list)) => found.extend(list),
            Ok(Err(error)) => failed(&extension, "metadata", error),
            Err(error) => failed(&extension, "metadata", format!("{error:#}")),
        }
    }
    found
}
