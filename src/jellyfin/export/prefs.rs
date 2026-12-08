//! Our display preferences written back as Jellyfin's `DisplayPreferences`, `HomeSection`, `ItemDisplayPreferences` and
//! `CustomItemDisplayPreferences`: the inverse of `import::settings::display_preferences`.

use laravel::db::{self, col, values};
use laravel::str::Uuid;
use serde_json::Value;

use crate::jellyfin::import::settings::{HOME_SECTIONS, INDEXING};
use crate::models::DisplayPreference;

/// The custom keys that are columns of `DisplayPreferences`, not rows of `CustomItemDisplayPreferences`.
const COLUMN_KEYS: [&str; 6] = ["chromecastVersion", "skipForwardLength", "skipBackLength", "enableNextVideoInfoOverlay", "tvhome", "dashboardTheme"];

/// Jellyfin's home section key, `homesection<order>`, as its order.
fn home_order(key: &str) -> Option<i64> {
    key.strip_prefix("homesection")?.parse().ok()
}

/// Replaces the rows of every (user, item, client) of our display preferences; Jellyfin's ids of `usersettings` and of keys stay as its own.
pub(super) async fn display_preferences() -> laravel::Result<u64> {
    let jellyfin = |table: &str| db::table(table).connection("jellyfin");
    let prefs = DisplayPreference::query().get().await?;
    let count = prefs.len() as u64;
    for p in prefs {
        let item = if p.key == "usersettings" { crate::jellyfin::name_id::guid("usersettings") } else { Uuid::parse_str(&p.key).unwrap_or_else(|_| crate::jellyfin::name_id::guid(&p.key)) };
        let (user, item, client) = (p.user_id.hyphenated().to_string().to_uppercase(), item.hyphenated().to_string().to_uppercase(), p.client.clone());
        let scope = |table: &str| jellyfin(table).filter(col("UserId").eq(user.as_str()) & col("ItemId").eq(item.as_str()) & col("Client").eq(client.as_str()));
        let homes: Vec<i64> = scope("DisplayPreferences").pluck("Id").await?;
        for home in homes {
            jellyfin("HomeSection").filter(col("DisplayPreferencesId").eq(home)).delete().await?;
        }
        scope("DisplayPreferences").delete().await?;
        scope("ItemDisplayPreferences").delete().await?;
        scope("CustomItemDisplayPreferences").delete().await?;

        let v = &p.value;
        let flag = |key: &str, default: bool| v[key].as_bool().unwrap_or(default);
        let custom = v["custom_prefs"].as_object();
        let text = |key: &str| custom.and_then(|c| c.get(key)).and_then(Value::as_str);
        let index_by = v["index_by"].as_str().and_then(|s| INDEXING.iter().position(|i| *i == s)).map(|i| i as i64);
        let number = |key: &str, default: i64| text(key).and_then(|s| s.parse().ok()).unwrap_or(default);
        let (scroll, chromecast) = (i64::from(v["scroll_direction"] == "Vertical"), i64::from(text("chromecastVersion") == Some("unstable")));
        let overlay = text("enableNextVideoInfoOverlay").map_or(1, |s| i64::from(s == "True"));
        let (tv_home, theme) = (text("tvhome").map(str::to_owned), text("dashboardTheme").map(str::to_owned));
        jellyfin("DisplayPreferences").insert(values! {
            UserId: user.as_str(), ItemId: item.as_str(), Client: client.as_str(),
            ShowSidebar: flag("show_sidebar", false), ShowBackdrop: flag("show_backdrop", true), ScrollDirection: scroll, IndexBy: index_by,
            SkipForwardLength: number("skipForwardLength", 30000), SkipBackwardLength: number("skipBackLength", 10000), ChromecastVersion: chromecast,
            EnableNextVideoInfoOverlay: overlay, DashboardTheme: theme, TvHome: tv_home,
        }).await?;
        let id: i64 = scope("DisplayPreferences").value("Id").await?.unwrap_or_default();
        for (key, kind) in custom.into_iter().flatten() {
            let Some(order) = home_order(key) else { continue };
            let kind = kind.as_str().and_then(|s| HOME_SECTIONS.iter().position(|h| *h == s)).unwrap_or(0) as i64;
            jellyfin("HomeSection").insert(values! { DisplayPreferencesId: id, Order: order, Type: kind }).await?;
        }
        if let Some(sort_by) = v["sort_by"].as_str() {
            let sort_order = i64::from(v["sort_order"] == "Descending");
            jellyfin("ItemDisplayPreferences").insert(values! {
                UserId: user.as_str(), ItemId: item.as_str(), Client: client.as_str(), ViewType: 0,
                RememberIndexing: flag("remember_indexing", false), IndexBy: index_by, RememberSorting: flag("remember_sorting", false),
                SortBy: sort_by, SortOrder: sort_order,
            }).await?;
        }
        for (key, value) in custom.into_iter().flatten() {
            if COLUMN_KEYS.contains(&key.as_str()) || home_order(key).is_some() {
                continue;
            }
            jellyfin("CustomItemDisplayPreferences").insert(values! { Client: client.as_str(), ItemId: item.as_str(), Key: key.as_str(), UserId: user.as_str(), Value: value.as_str() }).await?;
        }
    }
    Ok(count)
}
