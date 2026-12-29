//! The registry of the loaded extensions: what each one is, the lookups of them, and the mounts and external ids they declare.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, RwLock};

use super::manifest::{ExternalIdSpec, Manifest};
use crate::host::Server;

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

/// The loaded extensions stay a static: `with_hook`, `get`, `mount_of` and `external_ids` are synchronous. `mount_of` runs in
/// a middleware, `with_hook` in `dispatch` (on every playback and user change), and `external_ids` in crates outside this
/// one; making them wait for a service would change some twenty call sites at once.
pub(crate) static LOADED: LazyLock<RwLock<BTreeMap<String, Arc<Extension>>>> = LazyLock::new(Default::default);

pub fn get(id: &str) -> Option<Arc<Extension>> {
    LOADED.read().unwrap().get(id).cloned()
}

pub fn all() -> Vec<Arc<Extension>> {
    LOADED.read().unwrap().values().cloned().collect()
}

/// The external ids the enabled extensions declare, for the links of the items.
struct DeclaredIds;

impl larafin_item_resources::ExternalIds for DeclaredIds {
    fn declared(&self) -> Vec<larafin_item_resources::ExternalId> {
        external_ids().into_iter().map(|id| larafin_item_resources::ExternalId { key: id.key, name: id.name, url: id.url, types: id.types }).collect()
    }
}

#[laravel::container::singleton(as = dyn larafin_item_resources::ExternalIds)]
async fn declared_ids() -> laravel::Result<DeclaredIds> {
    Ok(DeclaredIds)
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

pub(crate) fn holds(path: &str, mount: &str) -> bool {
    let mount = mount.trim_end_matches('/');
    path.as_bytes().get(..mount.len()).is_some_and(|p| p.eq_ignore_ascii_case(mount.as_bytes())) && matches!(path.as_bytes().get(mount.len()), None | Some(b'/'))
}

pub(crate) fn same_mount(a: &str, b: &str) -> bool {
    a.trim_end_matches('/').eq_ignore_ascii_case(b.trim_end_matches('/'))
}

/// The paths of the server itself, which no mount may take (case ignored, as the routes are).
pub(crate) const RESERVED: [&str; 12] = ["/extensions", "/web", "/Users", "/Items", "/System", "/Sessions", "/Videos", "/Audio", "/Library", "/Startup", "/Auth", "/socket"];

/// Why a mount's path cannot be served, whoever holds it: an absolute path, not the server's.
pub(crate) fn shape_error(mount: &str) -> Option<&'static str> {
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
pub(crate) fn mounts_error(folder: &str, mounts: &[String]) -> Option<String> {
    mounts.iter().find_map(|mount| {
        let reason = shape_error(mount).or_else(|| {
            all().iter().any(|e| e.manifest.id != folder && e.enabled && e.manifest.mounts.iter().any(|m| same_mount(m, mount))).then_some("is already mounted by another extension")
        })?;
        Some(format!("mounts: `{mount}` {reason}"))
    })
}
