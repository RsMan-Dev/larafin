//! Loading the extensions from their folders: the first start, the watch that reloads a folder when it changes, and the enable switch.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use laravel::config::app::App;
use notify::{Event, RecursiveMode, Watcher};

use super::manifest::{API, Manifest};
use super::registry::{Extension, LOADED, mounts_error};
use super::service::Extensions;
use super::store::{ENABLED, put, value};
use super::translations::translations;
use super::web::clients;
use larafin_sockets::Sockets;

/// The `extensions` disk, `storage/extensions` unless `EXTENSIONS_ROOT` says otherwise.
pub fn dir() -> PathBuf {
    larafin_db::disk_file("extensions", "").unwrap_or_else(|_| laravel::config().section::<App>().storage_path("extensions"))
}

/// The first tick of the server loads every extension, then reloads one whenever its folder changes.
pub async fn start() -> laravel::Result<()> {
    let extensions = laravel::resolve::<Extensions>().await?;
    // Set once everything started: a failed start is tried again at the next tick.
    let mut watching = extensions.watching.lock().await;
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
pub(crate) fn bundled() -> PathBuf {
    laravel::config().section::<App>().resource_path("extensions")
}

pub(crate) fn folder_of(root: &Path, path: &Path) -> Option<String> {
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
    match laravel::resolve::<Extensions>().await {
        Ok(extensions) => {
            extensions.settings.lock().unwrap().clear();
        }
        Err(error) => tracing::error!(%error, "merged settings not forgotten"),
    }
}

/// Loads or unloads the extension of one folder; a broken one stays listed with its error.
pub(crate) async fn reload(folder: &str) -> laravel::Result<()> {
    let extensions = laravel::resolve::<Extensions>().await?;
    let local = dir().join(folder);
    let path = if local.join("extension.json").exists() { local.clone() } else { bundled().join(folder) };
    if !path.join("extension.json").exists() {
        LOADED.write().unwrap().retain(|_, e| e.dir != local);
        return Ok(());
    }
    let mut extension = load(folder, path, &extensions).await;
    extension.builtin = bundled().join(folder).join("extension.json").exists();
    if extension.error.is_some() {
        tracing::error!(extension = folder, error = extension.error.as_deref(), "extension not loaded");
    }
    LOADED.write().unwrap().insert(extension.manifest.id.clone(), Arc::new(extension));
    Ok(())
}

pub(crate) async fn load(folder: &str, dir: PathBuf, extensions: &Extensions) -> Extension {
    // The defaults come from the manifests: a load may change them, so every merged set is dropped.
    extensions.settings.lock().unwrap().clear();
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
    let budget = extensions.budget.clone();
    let server = match (error.is_none() && wasm.exists()).then(|| crate::host::Server::compile_sharing(wasm, &manifest, texts, budget)) {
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

pub(crate) fn stamp(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .filter_map(|e| e.metadata().ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .max()
        .unwrap_or(0)
}

pub async fn set_enabled(id: &str, enabled: bool) -> laravel::Result<()> {
    let sockets = laravel::resolve::<Sockets>().await?;
    put(id, ENABLED, if enabled { b"1".to_vec() } else { b"0".to_vec() }).await?;
    reload(id).await?;
    sockets.send_web(None, "ExtensionsChanged", clients(None).await?);
    Ok(())
}
