//! The sections read without the application's disk or container: at boot, before it exists, and in synchronous code.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::SystemTime;

use laravel::config::filesystems::DiskConfig;
use serde_json::Value;

/// The section's file on the local disk, relative to its root. Only letters and digits name a section.
pub fn file(key: &str) -> laravel::Result<String> {
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err(laravel::abort(404));
    }
    Ok(format!("jellyfin/configuration/{}.json", key.to_ascii_lowercase()))
}

type Stamp = Option<(SystemTime, u64)>;

/// The sections read, by file, with the date and size they were read at.
type Read = (Stamp, Arc<Value>);
// A static: read at boot, before the container exists (`known_proxies`, `cors_hosts`), and by synchronous code (`base_url`'s LazyLock), which cannot resolve a service.
static READ: LazyLock<Mutex<HashMap<PathBuf, Read>>> = LazyLock::new(Default::default);

/// A dashboard section as saved, parsed again only when its file changes: some callers ask on every request, and the
/// worker sees what the web process writes.
pub fn saved(key: &str) -> Arc<Value> {
    match local_root() {
        Some(root) => read_saved(&root, key),
        None => Default::default(),
    }
}

fn read_saved(root: &Path, key: &str) -> Arc<Value> {
    let file = root.join(format!("jellyfin/configuration/{key}.json"));
    let stamp: Stamp = std::fs::metadata(&file).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
    if let Some((_, known)) = READ.lock().unwrap_or_else(PoisonError::into_inner).get(&file).filter(|(at, _)| *at == stamp) {
        return known.clone();
    }
    let value: Arc<Value> = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).map(Arc::new).unwrap_or_default();
    READ.lock().unwrap_or_else(PoisonError::into_inner).insert(file, (stamp, value.clone()));
    value
}

/// The local disk's root: its configured one inside the application, else the environment's, as at boot.
fn local_root() -> Option<PathBuf> {
    match laravel::context::Context::current().map(|_| laravel::config()) {
        Some(config) => match config.filesystems.disks.get("local") {
            Some(DiskConfig::Local(local)) => Some(local.root.clone()),
            _ => None,
        },
        None => Some(std::env::var("LOCAL_DISK_ROOT").unwrap_or_else(|_| "storage/app/private".into()).into()),
    }
}

/// The dashboard's `KnownProxies`, trusted for `X-Forwarded-For` besides the local networks.
pub fn known_proxies() -> Vec<String> {
    proxies(&saved("network"))
}

fn proxies(network: &Value) -> Vec<String> {
    network["KnownProxies"].as_array().into_iter().flatten().filter_map(|s| s.as_str()).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect()
}

/// The dashboard's `CorsHosts` when they name origins; `*` (the default) allows any.
pub fn cors_hosts() -> Option<Vec<String>> {
    hosts(&saved("system"))
}

fn hosts(system: &Value) -> Option<Vec<String>> {
    let hosts: Vec<String> = system["CorsHosts"].as_array().into_iter().flatten().filter_map(|s| s.as_str()).map(str::to_owned).collect();
    Some(hosts).filter(|h| !h.is_empty() && !h.iter().any(|h| h == "*"))
}

/// Reads a section through `read_saved`, for the tests: the file under `root`, not the configured disk.
#[cfg(test)]
pub(crate) fn saved_under(root: &Path, key: &str) -> Arc<Value> {
    read_saved(root, key)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::testing::Scratch;

    use super::*;

    fn write(root: &Path, key: &str, text: &str) {
        let dir = root.join("jellyfin/configuration");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("{key}.json")), text).unwrap();
    }

    #[test]
    fn a_saved_section_is_read_from_its_file() {
        let scratch = Scratch::new("read-saved");
        write(&scratch.0, "network", r#"{"KnownProxies":["10.1.1.1"]}"#);
        assert_eq!(proxies(&saved_under(&scratch.0, "network")), vec!["10.1.1.1"]);
    }

    #[test]
    fn a_section_never_saved_reads_as_null() {
        let scratch = Scratch::new("read-missing");
        assert_eq!(*saved_under(&scratch.0, "system"), Value::Null);
    }

    #[test]
    fn a_damaged_file_reads_as_null_not_as_an_error() {
        let scratch = Scratch::new("read-damaged");
        write(&scratch.0, "system", "{\"CorsHosts\": [");
        assert_eq!(*saved_under(&scratch.0, "system"), Value::Null);
    }

    #[test]
    fn a_rewritten_file_of_another_size_is_read_again() {
        let scratch = Scratch::new("read-again");
        write(&scratch.0, "network", r#"{"KnownProxies":["10.1.1.1"]}"#);
        assert_eq!(proxies(&saved_under(&scratch.0, "network")), vec!["10.1.1.1"]);
        write(&scratch.0, "network", r#"{"KnownProxies":["10.2.2.2","10.3.3.3"]}"#);
        assert_eq!(proxies(&saved_under(&scratch.0, "network")).len(), 2);
    }

    #[test]
    fn known_proxies_drop_blank_entries_and_spaces() {
        assert_eq!(proxies(&json!({ "KnownProxies": [" 10.0.0.1 ", "", 7] })), vec!["10.0.0.1"]);
    }

    #[test]
    fn no_proxies_when_none_are_saved() {
        assert!(proxies(&Value::Null).is_empty());
    }

    #[test]
    fn cors_hosts_name_the_origins_saved() {
        assert_eq!(hosts(&json!({ "CorsHosts": ["https://a.example"] })), Some(vec!["https://a.example".to_owned()]));
    }

    #[test]
    fn cors_hosts_allow_any_origin_when_unset_or_starred() {
        assert_eq!(hosts(&Value::Null), None);
        assert_eq!(hosts(&json!({ "CorsHosts": ["*"] })), None);
    }

    #[test]
    fn file_names_a_section_by_its_lowercase_key() {
        assert_eq!(file("NETWORK").unwrap(), "jellyfin/configuration/network.json");
    }

    #[test]
    fn file_refuses_an_empty_or_punctuated_key() {
        assert!(file("").is_err());
        assert!(file("../system").is_err());
    }
}
