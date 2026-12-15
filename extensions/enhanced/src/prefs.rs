//! The switches each user turned on, kept under `user:<id>` in the extension's store.

use larafin_sdk::host;
use serde::{Deserialize, Serialize};

/// All off until the user turns them on; a key that is not a switch is refused.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Prefs {
    pub shortcuts: bool,
    pub random: bool,
}

fn key(user: &str) -> String {
    format!("user:{user}")
}

pub fn load(user: &str) -> Prefs {
    host::get(&key(user)).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// A body is an object of switches: serde would read an array as a struct, its fields by position.
pub fn parse(body: &[u8]) -> Result<Prefs, String> {
    let object: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    serde_json::from_value(serde_json::Value::Object(object)).map_err(|e| e.to_string())
}

pub fn save(user: &str, prefs: &Prefs) -> Result<(), String> {
    host::set(&key(user), &serde_json::to_vec(prefs).map_err(|e| e.to_string())?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Prefs, parse};

    #[test]
    fn switches_are_off_until_turned_on() {
        assert_eq!(parse(b"{}").unwrap(), Prefs::default());
        assert_eq!(parse(br#"{"random":true}"#).unwrap(), Prefs { shortcuts: false, random: true });
    }

    #[test]
    fn unknown_or_mistyped_switches_are_refused() {
        assert!(parse(br#"{"sleep":true}"#).is_err());
        assert!(parse(br#"{"random":"yes"}"#).is_err());
        assert!(parse(b"[]").is_err());
        assert!(parse(b"[true,false]").is_err());
    }
}
