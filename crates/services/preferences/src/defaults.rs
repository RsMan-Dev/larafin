//! Jellyfin's defaults of the sections, and how a section is written: the keys as Jellyfin names them.

use std::sync::LazyLock;

use serde::Serialize;
use serde_json::Value;

/// The `system` keys the server fills in: its name and cache size by default.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct SystemDefaults {
    server_name: String,
    cache_size: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct PortAuthorized {
    is_port_authorized: bool,
}

/// Adds typed keys over a section, as Jellyfin's object properties would be written.
fn overlay(out: &mut Value, fields: impl Serialize) {
    if let (Value::Object(map), Value::Object(fields)) = (out, serde_json::to_value(fields).expect("plain fields serialize")) {
        map.extend(fields);
    }
}

/// Jellyfin's defaults for the fields the dashboard pages read; keys as Jellyfin writes them.
// Value: dashboard sections are free-form configuration, stored and sent with Jellyfin's keys.
pub fn defaults(key: &str, server_name: &str) -> Value {
    // A static: the bundled defaults, parsed once and never changed.
    static ALL: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("../../../../resources/jellyfin/configuration.json")).expect("valid defaults"));
    let mut out = ALL.get(key).cloned().unwrap_or_else(|| Value::Object(Default::default()));
    if key == "system" {
        overlay(&mut out, SystemDefaults { server_name: server_name.to_owned(), cache_size: std::thread::available_parallelism().map_or(1, |n| n.get()) * 100 });
    }
    out
}

/// Jellyfin sets the port flag at every start (ApplicationHost.FindParts); we never move ports while running.
pub(crate) fn port_authorized(out: &mut Value) {
    overlay(out, PortAuthorized { is_port_authorized: true });
}

/// The fields a client sent: one left out keeps its stored or default value, as Jellyfin's XML store drops a null.
// Value: the section is stored as the JSON object of its type.
pub fn sent(body: impl Serialize) -> laravel::Result<Value> {
    let mut value = serde_json::to_value(body)?;
    if let Value::Object(map) = &mut value {
        map.retain(|_, v| !v.is_null());
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_default_section_is_an_object() {
        for key in ["system", "network", "encoding", "metadata", "livetv", "branding"] {
            assert!(defaults(key, "Larafin").is_object(), "{key} has an object default");
        }
    }

    #[test]
    fn an_unknown_section_defaults_to_an_empty_object() {
        assert_eq!(defaults("no-such-section", "Larafin"), Value::Object(Default::default()));
    }

    #[test]
    fn the_system_defaults_take_the_server_name() {
        assert_eq!(defaults("system", "Cinema")["ServerName"], "Cinema");
    }

    #[test]
    fn the_port_flag_is_set_after_stored_values() {
        let mut out = serde_json::json!({ "IsPortAuthorized": false, "Other": 1 });
        port_authorized(&mut out);
        assert_eq!(out["IsPortAuthorized"], true);
        assert_eq!(out["Other"], 1);
    }

    #[test]
    fn sent_leaves_out_the_nulls() {
        let sent = sent(serde_json::json!({ "A": null, "B": 2 })).unwrap();
        assert_eq!(sent, serde_json::json!({ "B": 2 }));
    }

    #[test]
    fn sent_keeps_an_empty_object_empty() {
        assert_eq!(sent(serde_json::json!({})).unwrap(), serde_json::json!({}));
    }
}
