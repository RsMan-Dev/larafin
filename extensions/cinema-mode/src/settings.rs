//! The administrator's settings, under the extension's own key: `host::settings` reads only the manifest's form.

use larafin_sdk::host;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub trailers: u8,
    pub unwatched_only: bool,
    pub preroll_parent: String,
    pub episodes: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { trailers: 2, unwatched_only: true, preroll_parent: String::new(), episodes: false }
    }
}

impl Settings {
    pub fn load() -> Self {
        host::get("settings").and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        host::set("settings", &serde_json::to_vec(self).unwrap_or_default());
    }

    /// The first thing wrong with these settings, for the administrator's form.
    pub fn check(&self) -> Result<(), String> {
        if self.trailers > 5 {
            return Err("trailers: 0 to 5".into());
        }
        let parent = &self.preroll_parent;
        if parent.len() > 64 || !parent.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
            return Err("preroll_parent: an id".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::Settings;

    #[test]
    fn defaults_and_checks() {
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings, Settings::default());
        assert_eq!((settings.trailers, settings.unwatched_only, settings.episodes), (2, true, false));
        assert!(settings.check().is_ok());
        assert!(Settings { trailers: 6, ..Settings::default() }.check().is_err());
        assert!(Settings { preroll_parent: "x/../y".into(), ..Settings::default() }.check().is_err());
        assert!(Settings { preroll_parent: "0f1e-2d".into(), ..Settings::default() }.check().is_ok());
    }
}
