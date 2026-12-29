//! The extensions' manifests: what an extension declares of itself in its `extension.json`, read as the contract this host speaks.

use serde::{Deserialize, Serialize};

/// The contract version this host speaks; a manifest naming another is not loaded.
pub(crate) const API: u32 = 1;

#[derive(Clone, Debug, Default, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Manifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: u32,
    pub description: String,
    /// `http`, `api`, `admin`, `media`, `segments`, `mail`.
    pub permissions: Vec<String>,
    /// Server hooks the component implements: `routes`, `events`, `tasks`, `segments`, `metadata`...
    pub hooks: Vec<String>,
    /// The web emplacements its `client.js` draws into (`player.controls`, `page:<id>`...): its module loads on the first one mounted.
    pub slots: Vec<String>,
    /// Absolute paths the server routes to its `routes` hook as well, as an api of its own (`/user_usage_stats`).
    pub mounts: Vec<String>,
    /// The events `events` delivers, by their WIT names (`playback-stop`...); empty takes them all.
    pub events: Vec<String>,
    pub tasks: Vec<TaskSpec>,
    /// The provider ids its items link to: `ProviderIds` key, name, URL with `{id}`.
    pub external_ids: Vec<ExternalIdSpec>,
    pub settings: Vec<Setting>,
    /// Off until the admin turns it on, for an extension that needs a service of its own.
    pub disabled_by_default: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(default)]
pub struct TaskSpec {
    pub name: String,
    pub title: String,
    /// Runs every this many hours; 0 only on demand.
    pub hours: u32,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(default)]
pub struct ExternalIdSpec {
    pub key: String,
    pub name: String,
    pub url: String,
    /// The item types it applies to (`Series`, `Movie`...); empty for all.
    pub types: Vec<String>,
}

/// A field of the extension's settings form in the dashboard.
#[derive(Clone, Debug, Default, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Setting {
    pub key: String,
    pub label: String,
    /// `text`, `secret`, `number`, `bool` or `select`.
    pub kind: String,
    pub default: serde_json::Value,
    pub help: String,
    pub options: Vec<String>,
    /// Where an empty value comes from: `tmdb_key`, the server's TMDB key. See `host_settings`.
    pub default_from: String,
}
