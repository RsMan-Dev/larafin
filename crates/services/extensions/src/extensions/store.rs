//! The key-value store an extension keeps under its id, and the settings the admin saves for it, merged with the manifest's defaults.

use std::collections::BTreeMap;

use larafin_db::ExtensionValue;

use super::registry::{Extension, get};
use super::service::Extensions;

pub(crate) const ENABLED: &str = ":enabled";

pub const SETTINGS: &str = ":settings";

pub async fn value(extension: &str, key: &str) -> laravel::Result<Option<Vec<u8>>> {
    Ok(ExtensionValue::first_where(ExtensionValue::extension.eq(extension) & ExtensionValue::key.eq(key)).await?.map(|v| v.value))
}

pub async fn put(extension: &str, key: &str, value: Vec<u8>) -> laravel::Result<()> {
    ExtensionValue::update_or_create(
        ExtensionValue::extension.eq(extension) & ExtensionValue::key.eq(key),
        laravel::model::create!(ExtensionValue { value, .. }),
    )
    .await?;
    if key == SETTINGS {
        laravel::resolve::<Extensions>().await?.settings.lock().unwrap().remove(extension);
    }
    Ok(())
}

pub(crate) async fn keys(extension: &str, prefix: &str) -> laravel::Result<Vec<String>> {
    ExtensionValue::query().filter(ExtensionValue::extension.eq(extension) & ExtensionValue::key.starts_with(prefix)).pluck(ExtensionValue::key).await
}

pub(crate) async fn values(extension: &str, prefix: &str) -> laravel::Result<Vec<(String, Vec<u8>)>> {
    Ok(ExtensionValue::query().filter(ExtensionValue::extension.eq(extension) & ExtensionValue::key.starts_with(prefix)).get().await?.into_iter().map(|v| (v.key, v.value)).collect())
}

pub(crate) async fn forget(extension: &str, key: &str) -> laravel::Result<()> {
    ExtensionValue::query().filter(ExtensionValue::extension.eq(extension) & ExtensionValue::key.eq(key)).delete().await?;
    Ok(())
}

/// The settings an extension sees: the manifest's defaults, overridden by what the admin saved.
pub async fn settings(id: &str) -> laravel::Result<BTreeMap<String, serde_json::Value>> {
    let extensions = laravel::resolve::<Extensions>().await?;
    if let Some(merged) = extensions.settings.lock().unwrap().get(id) {
        return Ok(merged.clone());
    }
    let mut merged: BTreeMap<String, serde_json::Value> = get(id).map(|e| e.manifest.settings.iter().map(|s| (s.key.clone(), s.default.clone())).collect()).unwrap_or_default();
    if let Some(stored) = value(id, SETTINGS).await? {
        // A value saved empty (null) keeps the default, so the extension still reads its type.
        merged.extend(serde_json::from_slice::<BTreeMap<String, serde_json::Value>>(&stored).unwrap_or_default().into_iter().filter(|(_, v)| !v.is_null()));
    }
    extensions.settings.lock().unwrap().insert(id.to_owned(), merged.clone());
    Ok(merged)
}

/// The settings an extension reads: an empty `default_from` field takes the server's value. Never saved or shown.
pub async fn host_settings(id: &str) -> laravel::Result<BTreeMap<String, serde_json::Value>> {
    let mut merged = settings(id).await?;
    for s in get(id).map(|e| e.manifest.settings.clone()).unwrap_or_default() {
        if s.default_from == "tmdb_key" && merged.get(&s.key).and_then(|v| v.as_str()).is_none_or(|v| v.trim().is_empty()) {
            merged.insert(s.key, serde_json::Value::String(laravel::config().section::<larafin_settings::Tmdb>().key.clone()));
        }
    }
    Ok(merged)
}

/// The settings an extension's web client reads: `secret` fields left out.
pub async fn public_settings(e: &Extension) -> laravel::Result<BTreeMap<String, serde_json::Value>> {
    let mut values = settings(&e.manifest.id).await?;
    values.retain(|k, _| e.manifest.settings.iter().any(|s| &s.key == k && s.kind != "secret"));
    Ok(values)
}
