//! The preferences as the server reads and writes them: a section over its defaults, and the typed reads kept in memory until saved.

use laravel::cache;
use laravel::config::Section;
use laravel::container::singleton;
use laravel::prelude::*;
use laravel::storage;
use larafin_settings::Server;
use serde_json::Value;

use crate::defaults::{defaults, port_authorized};
use crate::event::PreferencesSaved;
use crate::read::file;
use crate::typed::forget;

const LEGACY_KEY: &str = "jellyfin.legacy_authorization";
const THEME_KEY: &str = "larafin.web_theme";
const NETWORK_KEY: &str = "jellyfin.network";
const COUNTRY_KEY: &str = "jellyfin:country";
const CULTURE_KEY: &str = "jellyfin:culture";

/// The saved sections on the local disk, over Jellyfin's defaults for the server of this environment.
pub struct Preferences {
    server_name: String,
}

#[singleton]
async fn preferences(server: Section<Server>) -> laravel::Result<Preferences> {
    Ok(Preferences { server_name: server.name.clone() })
}

impl Preferences {
    /// A section as stored, over its defaults.
    pub async fn section(&self, key: &str) -> laravel::Result<Value> {
        let mut out = defaults(&key.to_ascii_lowercase(), &self.server_name);
        let disk = storage::disk("local")?;
        let file = file(key)?;
        if disk.exists(&file).await? {
            let stored: Value = disk.json(&file).await?;
            for (k, v) in stored.as_object().into_iter().flatten() {
                // Jellyfin's XML store drops a null, so a ServerConfiguration property reads back as its initializer.
                if v.is_null() && !out[k].is_null() && key.eq_ignore_ascii_case("system") { continue; }
                out[k] = v.clone();
            }
        }
        if key.eq_ignore_ascii_case("system") {
            port_authorized(&mut out);
        }
        Ok(out)
    }

    /// Writes a section, forgets what the server kept of it, then dispatches `PreferencesSaved`, so that its listeners read the saved values.
    pub async fn save(&self, key: &str, body: &Value) -> laravel::Result<()> {
        let previous_country = if key.eq_ignore_ascii_case("system") { Some(self.rating_country().await?) } else { None };
        storage::disk("local")?.put(&file(key)?, serde_json::to_vec(body)?).await?;
        self.forget(key).await?;
        PreferencesSaved { key: key.to_owned(), previous_country }.dispatch().await
    }

    async fn forget(&self, key: &str) -> laravel::Result<()> {
        let memory = cache::store("memory")?;
        if key.eq_ignore_ascii_case("system") {
            memory.forget(CULTURE_KEY).await?;
            memory.forget(COUNTRY_KEY).await?;
            memory.forget(LEGACY_KEY).await?;
            forget("system");
        }
        if key.eq_ignore_ascii_case("network") {
            memory.forget(NETWORK_KEY).await?;
        }
        if key.eq_ignore_ascii_case("webtheme") {
            memory.forget(THEME_KEY).await?;
        }
        Ok(())
    }

    /// `EnableLegacyAuthorization` as stored; false unless the operator turned it on (Jellyfin 12 default).
    pub async fn legacy_authorization(&self) -> laravel::Result<bool> {
        cache::store("memory")?
            .remember(LEGACY_KEY, 1.days(), || async {
                let disk = storage::disk("local")?;
                let file = file("system")?;
                if !disk.exists(&file).await? {
                    return Ok(false);
                }
                let stored: Value = disk.json(&file).await?;
                Ok(stored["EnableLegacyAuthorization"].as_bool().unwrap_or(false))
            })
            .await
    }

    /// The `network` section, read on every remote request: kept in memory until it is saved again.
    pub async fn network_settings(&self) -> laravel::Result<Value> {
        cache::store("memory")?.remember(NETWORK_KEY, 1.days(), || self.section("network")).await
    }

    /// The web UI's theme chosen in the general settings (`webtheme` section): `jellyfin` unless set to `elegantfin`.
    pub async fn web_theme(&self) -> laravel::Result<String> {
        cache::store("memory")?
            .remember(THEME_KEY, 1.days(), || async {
                let stored = self.section("webtheme").await?;
                Ok(if stored["Theme"] == "elegantfin" { "elegantfin" } else { "jellyfin" }.to_owned())
            })
            .await
    }

    /// The server's `MetadataCountryCode`, which picks the parental rating system. Kept in memory until the system section is saved.
    pub async fn rating_country(&self) -> laravel::Result<String> {
        cache::store("memory")?
            .remember(COUNTRY_KEY, 1.days(), || async {
                let system = self.section("system").await?;
                Ok(system["MetadataCountryCode"].as_str().unwrap_or("US").to_lowercase())
            })
            .await
    }

    /// The server's UI culture (`UICulture`), which names the languages of the tracks. Kept in memory until the system section is saved.
    pub async fn ui_culture(&self) -> laravel::Result<String> {
        cache::store("memory")?
            .remember(CULTURE_KEY, 1.days(), || async {
                let system = self.section("system").await?;
                Ok(system["UICulture"].as_str().unwrap_or("en-US").to_owned())
            })
            .await
    }
}

#[cfg(test)]
mod tests {
    use laravel::event;
    use laravel::storage;
    use serde_json::json;

    use crate::event::PreferencesSaved;
    use crate::testing::fresh_app;

    use super::*;

    fn preferences() -> Preferences {
        Preferences { server_name: "Test".to_owned() }
    }

    #[laravel::test(app = fresh_app)]
    async fn a_section_never_saved_reads_its_defaults(_app: Application) -> laravel::Result<()> {
        let _disk = storage::fake("local")?;
        assert_eq!(preferences().section("network").await?, defaults("network", "Test"));
        Ok(())
    }

    #[laravel::test(app = fresh_app)]
    async fn a_saved_field_replaces_its_default(_app: Application) -> laravel::Result<()> {
        let _disk = storage::fake("local")?;
        preferences().save("network", &json!({ "EnableRemoteAccess": false })).await?;
        assert_eq!(preferences().section("network").await?["EnableRemoteAccess"], false);
        Ok(())
    }

    #[laravel::test(app = fresh_app)]
    async fn a_null_saved_in_a_system_section_keeps_its_default(_app: Application) -> laravel::Result<()> {
        let _disk = storage::fake("local")?;
        preferences().save("system", &json!({ "ServerName": null })).await?;
        assert_eq!(preferences().section("system").await?["ServerName"], "Test");
        Ok(())
    }

    #[laravel::test(app = fresh_app)]
    async fn a_null_saved_in_another_section_is_kept(_app: Application) -> laravel::Result<()> {
        let _disk = storage::fake("local")?;
        preferences().save("network", &json!({ "EnableRemoteAccess": null })).await?;
        assert!(preferences().section("network").await?["EnableRemoteAccess"].is_null());
        Ok(())
    }

    #[laravel::test(app = fresh_app)]
    async fn a_section_name_in_capitals_reads_the_same_file(_app: Application) -> laravel::Result<()> {
        let disk = storage::fake("local")?;
        preferences().save("NETWORK", &json!({ "EnableRemoteAccess": false })).await?;
        assert!(disk.exists("jellyfin/configuration/network.json").await?);
        assert_eq!(preferences().section("Network").await?["EnableRemoteAccess"], false);
        Ok(())
    }

    #[laravel::test(app = fresh_app)]
    async fn a_damaged_section_file_is_an_error(_app: Application) -> laravel::Result<()> {
        let _disk = storage::fake("local")?;
        storage::disk("local")?.put("jellyfin/configuration/network.json", b"{".to_vec()).await?;
        assert!(preferences().section("network").await.is_err());
        Ok(())
    }

    #[laravel::test(app = fresh_app)]
    async fn a_saved_section_reads_back_as_saved(_app: Application) -> laravel::Result<()> {
        let _disk = storage::fake("local")?;
        let body = json!({ "KnownProxies": ["10.0.0.1"], "LocalNetworkSubnets": ["10.0.0.0/8"] });
        preferences().save("network", &body).await?;
        let read = preferences().section("network").await?;
        assert_eq!(read["KnownProxies"], body["KnownProxies"]);
        assert_eq!(read["LocalNetworkSubnets"], body["LocalNetworkSubnets"]);
        Ok(())
    }

    #[laravel::test(app = fresh_app)]
    async fn saving_dispatches_the_section_key(_app: Application) -> laravel::Result<()> {
        let _disk = storage::fake("local")?;
        let events = event::fake();
        preferences().save("Network", &json!({})).await?;
        events.assert_dispatched_where::<PreferencesSaved>(|e| e.key == "Network" && e.previous_country.is_none());
        Ok(())
    }

    #[laravel::test(app = fresh_app)]
    async fn saving_the_system_section_dispatches_the_country_before_the_save(_app: Application) -> laravel::Result<()> {
        let _disk = storage::fake("local")?;
        let events = event::fake();
        preferences().save("system", &json!({ "MetadataCountryCode": "FR" })).await?;
        events.assert_dispatched_where::<PreferencesSaved>(|e| e.key == "system" && e.previous_country.as_deref() == Some("us"));
        Ok(())
    }

    #[laravel::test(app = fresh_app)]
    async fn saving_forgets_what_was_kept_of_the_section(_app: Application) -> laravel::Result<()> {
        let _disk = storage::fake("local")?;
        assert_eq!(preferences().network_settings().await?["EnableRemoteAccess"], true);
        preferences().save("network", &json!({ "EnableRemoteAccess": false })).await?;
        assert_eq!(preferences().network_settings().await?["EnableRemoteAccess"], false);
        Ok(())
    }

    #[laravel::test(app = fresh_app)]
    async fn a_country_kept_in_memory_is_read_again_after_saving_the_system_section(_app: Application) -> laravel::Result<()> {
        let _disk = storage::fake("local")?;
        assert_eq!(preferences().rating_country().await?, "us");
        preferences().save("system", &json!({ "MetadataCountryCode": "FR" })).await?;
        assert_eq!(preferences().rating_country().await?, "fr");
        Ok(())
    }
}
