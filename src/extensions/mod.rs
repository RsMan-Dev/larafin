//! Extensions: one folder each under `storage/extensions`, holding `extension.json`, and optionally
//! `server.wasm` (a component of `wit/extension.wit`), `client.js` and `style.css` for the web client.
//! No hook runs on the path of a page: the client mounts its slots after the first render.

mod host;
pub mod calls;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::time::{Duration, UNIX_EPOCH};

use laravel::config::app::App;
use larafin_sockets::Sockets;
use notify::{Event, RecursiveMode, Watcher};
use serde::{Deserialize, Serialize};

use crate::models::ExtensionValue;

pub use host::{Caller, EventKind, PlaybackDecision, Request as HostRequest, Response as HostResponse, InProcess, Server, in_process_marks, UnlessInProcess, route_in_process};

/// The contract version this host speaks; a manifest naming another is not loaded.
pub const API: u32 = 1;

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

pub struct Extension {
    pub manifest: Manifest,
    pub dir: PathBuf,
    /// Changes with any file of the folder: the client's cache key.
    pub stamp: u64,
    pub enabled: bool,
    /// Shipped in the image: it can be turned off, never removed.
    pub builtin: bool,
    pub client: bool,
    pub style: bool,
    /// Its translations, `lang.<language>.yml`: the languages found.
    pub langs: Vec<String>,
    /// The same files parsed as JSON, sent to the web client in its language.
    pub strings: BTreeMap<String, serde_json::Value>,
    pub server: Option<Server>,
    pub error: Option<String>,
}

impl Extension {
    pub fn has(&self, hook: &str) -> bool {
        self.enabled && self.server.is_some() && self.manifest.hooks.iter().any(|h| h == hook)
    }

    pub fn may(&self, permission: &str) -> bool {
        self.manifest.permissions.iter().any(|p| p == permission)
    }
}

/// What the web client loads, shared with every page.
#[derive(Serialize, schemars::JsonSchema)]
pub struct Client {
    id: String,
    module: Option<String>,
    style: Option<String>,
    /// `lang.<language>.yml` URLs, one per language it ships.
    texts: Vec<String>,
    /// Its texts in the request's language only, parsed; the URL of `texts` is the fallback.
    strings: BTreeMap<String, serde_json::Value>,
    slots: Vec<String>,
    /// Its public settings, the `secret` ones left out: read without a request of its own.
    settings: BTreeMap<String, serde_json::Value>,
}

static LOADED: LazyLock<RwLock<BTreeMap<String, Arc<Extension>>>> = LazyLock::new(Default::default);
static WATCHING: tokio::sync::Mutex<bool> = tokio::sync::Mutex::const_new(false);
const ENABLED: &str = ":enabled";
pub const SETTINGS: &str = ":settings";
/// The merged settings per extension: emptied when they are saved or the manifests load again.
static SETTINGS_CACHE: LazyLock<Mutex<HashMap<String, BTreeMap<String, serde_json::Value>>>> = LazyLock::new(Default::default);

/// The `extensions` disk, `storage/extensions` unless `EXTENSIONS_ROOT` says otherwise.
pub fn dir() -> PathBuf {
    crate::models::disk_file("extensions", "").unwrap_or_else(|_| laravel::config().section::<App>().storage_path("extensions"))
}

pub fn get(id: &str) -> Option<Arc<Extension>> {
    LOADED.read().unwrap().get(id).cloned()
}

pub fn all() -> Vec<Arc<Extension>> {
    LOADED.read().unwrap().values().cloned().collect()
}

/// The external ids the enabled extensions declare.
pub fn external_ids() -> Vec<ExternalIdSpec> {
    all().into_iter().filter(|e| e.enabled).flat_map(|e| e.manifest.external_ids.clone()).collect()
}

pub fn with_hook(hook: &str) -> Vec<Arc<Extension>> {
    all().into_iter().filter(|e| e.has(hook)).collect()
}

/// The enabled extension whose mount holds the request path (leading `/`, casing ignored).
pub fn mount_of(path: &str) -> Option<Arc<Extension>> {
    LOADED.read().unwrap().values().find(|e| e.enabled && e.manifest.mounts.iter().any(|m| holds(path, m))).cloned()
}

fn holds(path: &str, mount: &str) -> bool {
    let mount = mount.trim_end_matches('/');
    path.as_bytes().get(..mount.len()).is_some_and(|p| p.eq_ignore_ascii_case(mount.as_bytes())) && matches!(path.as_bytes().get(mount.len()), None | Some(b'/'))
}

fn same_mount(a: &str, b: &str) -> bool {
    a.trim_end_matches('/').eq_ignore_ascii_case(b.trim_end_matches('/'))
}

/// The paths of the server itself, which no mount may take (case ignored, as the routes are).
const RESERVED: [&str; 12] = ["/extensions", "/web", "/Users", "/Items", "/System", "/Sessions", "/Videos", "/Audio", "/Library", "/Startup", "/Auth", "/socket"];

/// Why a mount's path cannot be served, whoever holds it: an absolute path, not the server's.
fn shape_error(mount: &str) -> Option<&'static str> {
    if !mount.starts_with('/') {
        Some("must start with /")
    } else if mount.contains(['{', '*', '?']) || mount.contains("..") {
        Some("takes no parameter, wildcard or ..")
    } else if mount == "/" {
        Some("cannot be /")
    } else if RESERVED.iter().any(|r| mount.get(..r.len()).is_some_and(|p| p.eq_ignore_ascii_case(r))) {
        Some("is a path of the server")
    } else {
        None
    }
}

/// Why a manifest's mounts cannot be served: a bad path, or one an active extension already holds.
fn mounts_error(folder: &str, mounts: &[String]) -> Option<String> {
    mounts.iter().find_map(|mount| {
        let reason = shape_error(mount).or_else(|| {
            all().iter().any(|e| e.manifest.id != folder && e.enabled && e.manifest.mounts.iter().any(|m| same_mount(m, mount))).then_some("is already mounted by another extension")
        })?;
        Some(format!("mounts: `{mount}` {reason}"))
    })
}


/// The web clients, with their texts in `lang` (when they ship it) and their public settings.
pub async fn clients(lang: Option<&str>) -> laravel::Result<Vec<Client>> {
    let mut clients = Vec::new();
    for e in all().iter().filter(|e| e.enabled && (e.client || e.style)) {
        let settings = public_settings(e).await?;
        let strings = lang.and_then(|l| e.strings.get(l).map(|v| (l.to_owned(), v.clone()))).into_iter().collect();
        clients.push(Client { id: e.manifest.id.clone(), module: e.client.then(|| shown(e, "client.js")), style: e.style.then(|| shown(e, "style.css")), texts: texts(e), strings, slots: e.manifest.slots.clone(), settings });
    }
    Ok(clients)
}

/// The language an extension's texts are sent in: the `larafin-language` cookie the user chose, else the first `Accept-Language` tag.
pub fn wanted_language(cookie: Option<&str>, accept: Option<&str>) -> Option<String> {
    let tag = cookie.filter(|c| !c.is_empty()).or(accept)?;
    let lang = tag.split(['-', '_']).next()?.trim().to_ascii_lowercase();
    (!lang.is_empty() && lang != "*").then_some(lang)
}

/// The URL of one file of an extension, its stamp in the path: the cache never serves a stale file.
fn shown(e: &Extension, file: &str) -> String {
    format!("/extensions/{}/{}/{file}", e.manifest.id, e.stamp)
}

/// The `lang.<language>.yml` URLs of an extension, one per language it ships, whether it is enabled or not.
pub fn texts(e: &Extension) -> Vec<String> {
    e.langs.iter().map(|l| shown(e, &format!("lang.{l}.yml"))).collect()
}

/// The first tick of the server loads every extension, then reloads one whenever its folder changes.
pub async fn start() -> laravel::Result<()> {
    // Set once everything started: a failed start is tried again at the next tick.
    let mut watching = WATCHING.lock().await;
    if *watching {
        return Ok(());
    }
    load_all().await?;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<PathBuf>();
    let root = dir();
    tokio::fs::create_dir_all(&root).await?;
    let sockets = laravel::resolve::<Sockets>().await?;
    let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
        // Loading an extension opens its files: reacting to those reads would reload it forever.
        if let Ok(event) = event && !event.kind.is_access() {
            event.paths.into_iter().for_each(|p| drop(tx.send(p)));
        }
    })
    .map_err(|e| laravel::Error::msg(e.to_string()))?;
    watcher.watch(&root, RecursiveMode::Recursive).map_err(|e| laravel::Error::msg(e.to_string()))?;
    laravel::task::spawn(async move {
        let _watcher = watcher;
        while let Some(first) = rx.recv().await {
            // A build writes several files: wait for the burst to end, then reload each folder once.
            tokio::time::sleep(Duration::from_millis(300)).await;
            let mut touched = vec![first];
            while let Ok(path) = rx.try_recv() {
                touched.push(path);
            }
            let mut ids: Vec<String> = touched.iter().filter_map(|p| folder_of(&root, p)).collect();
            ids.sort();
            ids.dedup();
            for id in &ids {
                if let Err(error) = reload(id).await {
                    tracing::error!(%error, extension = id, "extension not reloaded");
                }
            }
            match clients(None).await {
                Ok(clients) => sockets.send_web(None, "ExtensionsChanged", clients),
                Err(error) => tracing::error!(%error, "extensions not sent"),
            }
        }
    });
    *watching = true;
    Ok(())
}

/// The extensions built into the image: loaded from there, never copied, so none can be deleted; a folder of the same id in `dir()` overrides one.
fn bundled() -> PathBuf {
    laravel::config().section::<App>().resource_path("extensions")
}

fn folder_of(root: &Path, path: &Path) -> Option<String> {
    path.strip_prefix(root).ok()?.components().next()?.as_os_str().to_str().map(str::to_owned)
}

pub async fn load_all() -> laravel::Result<()> {
    let mut names = Vec::new();
    for root in [bundled(), dir()] {
        if let Ok(mut entries) = tokio::fs::read_dir(root).await {
            while let Some(entry) = entries.next_entry().await? {
                if entry.file_type().await?.is_dir() {
                    names.push(entry.file_name().to_string_lossy().into_owned());
                }
            }
        }
    }
    names.sort();
    names.dedup();
    for name in names {
        reload(&name).await?;
    }
    Ok(())
}

/// Forgets every loaded extension and its merged settings: the tests start from an empty registry.
#[doc(hidden)]
pub async fn unload_all() {
    LOADED.write().unwrap().clear();
    SETTINGS_CACHE.lock().unwrap().clear();
}

/// Loads or unloads the extension of one folder; a broken one stays listed with its error.
pub async fn reload(folder: &str) -> laravel::Result<()> {
    let local = dir().join(folder);
    let path = if local.join("extension.json").exists() { local.clone() } else { bundled().join(folder) };
    if !path.join("extension.json").exists() {
        LOADED.write().unwrap().retain(|_, e| e.dir != local);
        return Ok(());
    }
    let mut extension = load(folder, path).await;
    extension.builtin = bundled().join(folder).join("extension.json").exists();
    if extension.error.is_some() {
        tracing::error!(extension = folder, error = extension.error.as_deref(), "extension not loaded");
    }
    LOADED.write().unwrap().insert(extension.manifest.id.clone(), Arc::new(extension));
    Ok(())
}

async fn load(folder: &str, dir: PathBuf) -> Extension {
    // The defaults come from the manifests: a load may change them, so every merged set is dropped.
    SETTINGS_CACHE.lock().unwrap().clear();
    let manifest = tokio::fs::read(dir.join("extension.json")).await.map_err(|e| e.to_string()).and_then(|b| serde_json::from_slice::<Manifest>(&b).map_err(|e| e.to_string()));
    let (mut manifest, mut error) = match manifest {
        Ok(manifest) => (manifest, None),
        Err(e) => (Manifest::default(), Some(format!("extension.json: {e}"))),
    };
    if manifest.id != folder && error.is_none() {
        error = Some(format!("the folder is `{folder}` but the id is `{}`", manifest.id));
    }
    if manifest.api != API && error.is_none() {
        error = Some(format!("contract {} wanted, this server speaks {API}", manifest.api));
    }
    if error.is_none() {
        error = mounts_error(folder, &manifest.mounts);
    }
    // Kept under its folder: a manifest naming another id must not take that extension's place.
    manifest.id = folder.to_owned();
    let files = dir.clone();
    let (stamp, langs, texts, strings, client, style) = laravel::task::spawn_blocking(move || {
        let (langs, texts, strings) = translations(&files);
        (stamp(&files), langs, Arc::new(texts), strings, files.join("client.js").exists(), files.join("style.css").exists())
    })
    .await
    .unwrap_or_default();
    let wasm = dir.join("server.wasm");
    let server = match (error.is_none() && wasm.exists()).then(|| host::Server::compile(wasm, &manifest, texts)) {
        Some(compiling) => match compiling.await {
            Ok(server) => Some(server),
            Err(e) => {
                error = Some(format!("server.wasm: {e}"));
                None
            }
        },
        None => None,
    };
    let enabled = error.is_none() && value(&manifest.id, ENABLED).await.ok().flatten().map_or(!manifest.disabled_by_default, |v| v != b"0");
    Extension { stamp, langs, strings, builtin: false, client, style, manifest, dir, enabled, server, error }
}

/// The languages an extension ships, and its texts: each `lang.<language>.yml` flattened to dotted keys
/// (`title`, `manifest.settings.key.label`). A file that does not parse is ignored, with a log line.
fn translations(dir: &Path) -> (Vec<String>, host::Texts, BTreeMap<String, serde_json::Value>) {
    let mut langs = Vec::new();
    let mut texts = host::Texts::new();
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

fn flatten(prefix: &str, value: &serde_yaml_ng::Value, out: &mut HashMap<String, String>) {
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

fn stamp(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .filter_map(|e| e.metadata().ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .max()
        .unwrap_or(0)
}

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
        SETTINGS_CACHE.lock().unwrap().remove(extension);
    }
    Ok(())
}

pub async fn keys(extension: &str, prefix: &str) -> laravel::Result<Vec<String>> {
    ExtensionValue::query().filter(ExtensionValue::extension.eq(extension) & ExtensionValue::key.starts_with(prefix)).pluck(ExtensionValue::key).await
}

pub async fn values(extension: &str, prefix: &str) -> laravel::Result<Vec<(String, Vec<u8>)>> {
    Ok(ExtensionValue::query().filter(ExtensionValue::extension.eq(extension) & ExtensionValue::key.starts_with(prefix)).get().await?.into_iter().map(|v| (v.key, v.value)).collect())
}

pub async fn forget(extension: &str, key: &str) -> laravel::Result<()> {
    ExtensionValue::query().filter(ExtensionValue::extension.eq(extension) & ExtensionValue::key.eq(key)).delete().await?;
    Ok(())
}

/// The settings an extension sees: the manifest's defaults, overridden by what the admin saved.
pub async fn settings(id: &str) -> laravel::Result<BTreeMap<String, serde_json::Value>> {
    if let Some(merged) = SETTINGS_CACHE.lock().unwrap().get(id) {
        return Ok(merged.clone());
    }
    let mut merged: BTreeMap<String, serde_json::Value> = get(id).map(|e| e.manifest.settings.iter().map(|s| (s.key.clone(), s.default.clone())).collect()).unwrap_or_default();
    if let Some(stored) = value(id, SETTINGS).await? {
        // A value saved empty (null) keeps the default, so the extension still reads its type.
        merged.extend(serde_json::from_slice::<BTreeMap<String, serde_json::Value>>(&stored).unwrap_or_default().into_iter().filter(|(_, v)| !v.is_null()));
    }
    SETTINGS_CACHE.lock().unwrap().insert(id.to_owned(), merged.clone());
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

/// The tasks running, by progress key: one run of each at a time, however it was started.
static RUNNING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

/// Frees its task's place when the run ends, even by a panic.
struct Running(String);

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.lock().unwrap().remove(&self.0);
    }
}

/// Whether a task is running, by its progress key `extension:<id>:<name>`.
pub fn running(progress: &str) -> bool {
    RUNNING.lock().unwrap().contains(progress)
}

/// Runs one of an extension's tasks to its end, its progress kept as the scheduled tasks keep theirs.
pub async fn run_task(extension: Arc<Extension>, name: String) {
    let progress = format!("extension:{}:{name}", extension.manifest.id);
    if !RUNNING.lock().unwrap().insert(progress.clone()) {
        return;
    }
    let _running = Running(progress.clone());
    if let Err(error) = calls::run_task(&extension, &name, &progress).await {
        tracing::error!(%error, extension = extension.manifest.id, task = name, "extension task failed");
    }
    let finished = laravel::now().timestamp().as_second().to_string().into_bytes();
    drop(put(&extension.manifest.id, &format!(":ran:{name}"), finished).await);
}

/// Hourly: starts the extensions' tasks whose period has passed since they last ran.
pub async fn schedule() -> laravel::Result<()> {
    let now = laravel::now().timestamp().as_second();
    for extension in with_hook("tasks") {
        for task in extension.manifest.tasks.iter().filter(|t| t.hours > 0) {
            let ran = value(&extension.manifest.id, &format!(":ran:{}", task.name)).await?.and_then(|b| String::from_utf8(b).ok()?.parse::<i64>().ok());
            if ran.is_none_or(|at| now - at >= i64::from(task.hours) * 3600) {
                // Marked now, so a long run is not started twice.
                put(&extension.manifest.id, &format!(":ran:{}", task.name), now.to_string().into_bytes()).await?;
                laravel::task::spawn(run_task(extension.clone(), task.name.clone()));
            }
        }
    }
    Ok(())
}

pub async fn set_enabled(id: &str, enabled: bool) -> laravel::Result<()> {
    let sockets = laravel::resolve::<Sockets>().await?;
    put(id, ENABLED, if enabled { b"1".to_vec() } else { b"0".to_vec() }).await?;
    reload(id).await?;
    sockets.send_web(None, "ExtensionsChanged", clients(None).await?);
    Ok(())
}

/// The migration that turns on the extensions an admin configured before `:enabled` was written on save.
pub async fn keep_configured_enabled(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {
    let insert = if tx.driver() == laravel::db::Driver::Postgres { "INSERT INTO extension_values (extension, key, value, created_at, updated_at) VALUES ($1, ':enabled', $2, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)" } else { "INSERT INTO extension_values (extension, key, value, created_at, updated_at) VALUES (?, ':enabled', ?, CURRENT_TIMESTAMP, CURRENT_TIMESTAMP)" };
    for row in tx.query("SELECT extension FROM extension_values WHERE key = ':settings' AND extension NOT IN (SELECT extension FROM extension_values WHERE key = ':enabled')").select().await? {
        let extension: String = row.try_get("extension")?;
        tx.query(insert).bind(extension).bind(b"1".to_vec()).statement().await?;
    }
    Ok(())
}

/// `fr` for `lang.fr.yml`; a file name that is not a translation gives `None`.
pub fn lang_of(file: &str) -> Option<&str> {
    file.strip_prefix("lang.")?.strip_suffix(".yml").filter(|l| (2..=3).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_lowercase()))
}

/// A web module of an extension, `client.js` or one it imports: a plain `name.js`, nothing that leaves its folder.
pub fn is_module(file: &str) -> bool {
    file.strip_suffix(".js").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'))
}

#[cfg(test)]
mod lang_tests {
    #[test]
    fn the_texts_sent_follow_the_cookie_then_the_browser() {
        assert_eq!(super::wanted_language(Some("en-US"), Some("fr-FR")), Some("en".into()));
        assert_eq!(super::wanted_language(Some(""), Some("fr-FR")), Some("fr".into()));
        assert_eq!(super::wanted_language(None, Some("*")), None);
        assert_eq!(super::wanted_language(None, None), None);
    }

    #[test]
    fn lang_of_reads_only_translation_files() {
        assert_eq!(super::lang_of("lang.fr.yml"), Some("fr"));
        assert_eq!(super::lang_of("lang.../x.yml"), None);
        assert_eq!(super::lang_of("client.js"), None);
        assert!(super::is_module("client.js") && super::is_module("quality-tags.js"));
        assert!(!super::is_module("../x.js") && !super::is_module(".js") && !super::is_module("a.js.map"));
    }
}

#[cfg(test)]
mod slot_tests {
    #[test]
    fn manifest_slots_reach_the_client() {
        let manifest: super::Manifest = serde_json::from_str(r#"{"id":"x","slots":["player.controls","page:x"]}"#).unwrap();
        let client = super::Client { id: manifest.id.clone(), module: None, style: None, texts: vec![], strings: Default::default(), slots: manifest.slots.clone(), settings: Default::default() };
        assert_eq!(serde_json::to_value(&client).unwrap()["slots"], serde_json::json!(["player.controls", "page:x"]));
    }
}
