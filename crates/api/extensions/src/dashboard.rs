//! The dashboard's list and settings of the extensions, and their tasks run by hand.

use std::collections::BTreeMap;

use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::validation::Valid;
use serde::Serialize;
use serde_json::Value;

use larafin_db::{AdminPolicy, User};
use larafin_extensions::Manifest;
use larafin_json::Json;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    #[serde(flatten)]
    manifest: Manifest,
    enabled: bool,
    builtin: bool,
    error: Option<String>,
    server: bool,
    client: bool,
    texts: Vec<String>,
    values: BTreeMap<String, Value>,
    /// The secret settings that hold a value: their `values` come back empty.
    filled: Vec<String>,
}

/// `GET /extensions`
pub async fn index(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Vec<Listed>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut listed = Vec::new();
    for e in larafin_extensions::all() {
        let mut values = larafin_extensions::settings(&e.manifest.id).await?;
        let secrets: Vec<String> = e.manifest.settings.iter().filter(|s| s.kind == "secret").map(|s| s.key.clone()).collect();
        let filled: Vec<String> = secrets.iter().filter(|k| values.get(*k).and_then(Value::as_str).is_some_and(|v| !v.is_empty())).cloned().collect();
        for key in secrets {
            values.insert(key, Value::String(String::new()));
        }
        listed.push(Listed {
            values,
            filled,
            manifest: e.manifest.clone(),
            enabled: e.enabled,
            builtin: e.builtin,
            error: e.error.clone(),
            server: e.server.is_some(),
            client: e.client,
            texts: larafin_extensions::texts(&e),
        });
    }
    Ok(Json(listed))
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[validate(anyone)]
pub struct Update {
    enabled: Option<bool>,
    values: Option<BTreeMap<String, Value>>,
    /// Secret settings to erase: unlike an empty value, which keeps the saved one.
    clear: Option<Vec<String>>,
}

/// `POST /extensions/{id}`: turns an extension on or off, or saves its settings.
pub async fn update(Authenticated(me): Authenticated<User>, Params(id): Params<String>, Valid(update): Valid<Update>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let extension = larafin_extensions::get(&id).ok_or_else(|| laravel::abort(404))?;
    if update.values.is_some() || update.clear.is_some() {
        let current = larafin_extensions::settings(&id).await?;
        let values = update.values.unwrap_or_else(|| current.clone());
        let clear = update.clear.unwrap_or_default();
        let secret = |k: &str| extension.manifest.settings.iter().any(|s| s.key == k && s.kind == "secret");
        // An empty secret leaves the saved one in place: the form never receives it.
        let known: BTreeMap<String, Value> = values
            .into_iter()
            .filter(|(k, _)| extension.manifest.settings.iter().any(|s| &s.key == k))
            .filter(|(k, _)| !(clear.contains(k) && secret(k)))
            .map(|(k, v)| {
                let v = if secret(&k) && (v.is_null() || v.as_str() == Some("")) { current.get(&k).cloned().unwrap_or(v) } else { v };
                (k, v)
            })
            .collect();
        larafin_extensions::put(&id, larafin_extensions::SETTINGS, serde_json::to_vec(&known)?).await?;
    }
    if let Some(enabled) = update.enabled {
        larafin_extensions::set_enabled(&id, enabled).await?;
    }
    Ok(NoContent)
}

/// `GET /extensions/{id}/settings`: what its web client may read, `secret` fields left out.
pub async fn settings(Authenticated(_me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<BTreeMap<String, Value>>> {
    let extension = larafin_extensions::get(&id).filter(|e| e.enabled).ok_or_else(|| laravel::abort(404))?;
    Ok(Json(larafin_extensions::public_settings(&extension).await?))
}

/// `POST /extensions/{id}/tasks/{name}`: runs one of the extension's tasks in the background.
pub async fn run_task(Authenticated(me): Authenticated<User>, Params((id, name)): Params<(String, String)>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let extension = larafin_extensions::get(&id).filter(|e| e.manifest.tasks.iter().any(|t| t.name == name)).ok_or_else(|| laravel::abort(404))?;
    laravel::task::spawn(larafin_extensions::run_task(extension, name));
    Ok(NoContent)
}
