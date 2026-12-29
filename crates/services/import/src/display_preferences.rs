//! Our display preferences, as Jellyfin's `DisplayPreferences`, `HomeSection`, `ItemDisplayPreferences` and `CustomItemDisplayPreferences` rows, joined back per user, item and client.

use std::collections::{BTreeMap, HashMap, HashSet};

use laravel::db::{self, Values, values};
use laravel::str::Uuid;
use serde::{Deserialize, Serialize};

use crate::convert::now;
use crate::tables::read;

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct PrefRow {
    Id: i64,
    UserId: Uuid,
    ItemId: Uuid,
    Client: String,
    ShowSidebar: i64,
    ShowBackdrop: i64,
    ScrollDirection: i64,
    IndexBy: Option<i64>,
    SkipForwardLength: i64,
    SkipBackwardLength: i64,
    ChromecastVersion: i64,
    EnableNextVideoInfoOverlay: i64,
    DashboardTheme: Option<String>,
    TvHome: Option<String>,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct ItemPrefRow {
    UserId: Uuid,
    ItemId: Uuid,
    Client: String,
    RememberIndexing: i64,
    IndexBy: Option<i64>,
    RememberSorting: i64,
    SortBy: String,
    SortOrder: i64,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct CustomRow {
    UserId: Uuid,
    ItemId: Uuid,
    Client: String,
    Key: String,
    Value: Option<String>,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct HomeRow {
    DisplayPreferencesId: i64,
    Order: i64,
    Type: i64,
}

pub const HOME_SECTIONS: [&str; 10] = ["none", "smalllibrarytiles", "librarybuttons", "activerecordings", "resume", "resumeaudio", "latestmedia", "nextup", "livetv", "resumebook"];

pub const INDEXING: [&str; 3] = ["PremiereDate", "ProductionYear", "CommunityRating"];

/// A `DisplayPreferencesDto` as we store it; the keys are the ones `/DisplayPreferences` serves.
#[derive(Default, Serialize, Deserialize)]
pub struct DisplayValue {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_sidebar: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_backdrop: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scroll_direction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub index_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_order: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remember_indexing: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remember_sorting: Option<bool>,
    #[serde(default, deserialize_with = "nullable")]
    pub custom_prefs: BTreeMap<String, Option<String>>,
}

/// A `null` map is an empty one.
fn nullable<'de, D: serde::Deserializer<'de>>(d: D) -> Result<BTreeMap<String, Option<String>>, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or_default())
}

/// The three tables Jellyfin splits a `DisplayPreferencesDto` into, joined back per (user, id, client).
pub(crate) async fn display_preferences(users: &HashSet<Uuid>) -> laravel::Result<Vec<Values>> {
    let mut all: HashMap<(Uuid, Uuid, String), DisplayValue> = HashMap::new();
    let homes: Vec<HomeRow> = read("HomeSection").await?;
    for p in read::<PrefRow>("DisplayPreferences").await? {
        let e = all.entry((p.UserId, p.ItemId, p.Client)).or_default();
        e.show_sidebar = Some(p.ShowSidebar != 0);
        e.show_backdrop = Some(p.ShowBackdrop != 0);
        e.scroll_direction = Some(if p.ScrollDirection == 1 { "Vertical" } else { "Horizontal" }.to_owned());
        e.index_by = p.IndexBy.and_then(|i| INDEXING.get(usize::try_from(i).ok()?)).map(|i| (*i).to_owned()).or(e.index_by.take());
        let custom = [
            ("chromecastVersion", Some(if p.ChromecastVersion == 1 { "unstable" } else { "stable" }.to_owned())),
            ("skipForwardLength", Some(p.SkipForwardLength.to_string())),
            ("skipBackLength", Some(p.SkipBackwardLength.to_string())),
            ("enableNextVideoInfoOverlay", Some(if p.EnableNextVideoInfoOverlay != 0 { "True" } else { "False" }.to_owned())),
            ("tvhome", p.TvHome),
            ("dashboardTheme", p.DashboardTheme),
        ];
        e.custom_prefs.extend(custom.into_iter().map(|(k, v)| (k.to_owned(), v)));
        for h in homes.iter().filter(|h| h.DisplayPreferencesId == p.Id) {
            let kind = HOME_SECTIONS.get(usize::try_from(h.Type).unwrap_or(0)).copied().unwrap_or("none");
            e.custom_prefs.insert(format!("homesection{}", h.Order), Some(kind.to_owned()));
        }
    }
    for p in read::<ItemPrefRow>("ItemDisplayPreferences").await? {
        let e = all.entry((p.UserId, p.ItemId, p.Client)).or_default();
        e.sort_by = Some(p.SortBy);
        e.sort_order = Some(if p.SortOrder == 1 { "Descending" } else { "Ascending" }.to_owned());
        e.remember_indexing = Some(p.RememberIndexing != 0);
        e.remember_sorting = Some(p.RememberSorting != 0);
        e.index_by = p.IndexBy.and_then(|i| INDEXING.get(usize::try_from(i).ok()?)).map(|i| (*i).to_owned()).or(e.index_by.take());
    }
    for c in read::<CustomRow>("CustomItemDisplayPreferences").await? {
        all.entry((c.UserId, c.ItemId, c.Client)).or_default().custom_prefs.insert(c.Key, c.Value);
    }
    let settings = larafin_db::name_id::guid("usersettings");
    Ok(all
        .into_iter()
        .filter(|((user, ..), _)| users.contains(user))
        .map(|((user, item, client), p)| {
            // The client sends the text id; Jellyfin keeps its MD5, so only `usersettings` can be named back.
            let key = if item == settings { "usersettings".to_owned() } else { item.simple().to_string() };
            values! { user_id: user, key: key, client: client, value: db::Json(p), created_at: now(), updated_at: now() }
        })
        .collect())
}
