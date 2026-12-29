//! The display preferences a client saves per user and client, as `/DisplayPreferences/{id}` shows them.

use std::collections::BTreeMap;

use laravel::prelude::*;
use serde::{Deserialize, Serialize};

use larafin_configuration::{ScrollDirection, SortOrder};
use larafin_db::{DisplayPreference, User};
use larafin_json::Json;

/// Display preferences as sent to clients; stored values are read back in snake_case.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default, rename_all(serialize = "PascalCase"))]
#[schemars(rename_all = "PascalCase")]
pub struct DisplayPrefs {
    id: String,
    client: String,
    sort_by: String,
    sort_order: SortOrder,
    remember_indexing: bool,
    remember_sorting: bool,
    primary_image_height: i64,
    primary_image_width: i64,
    scroll_direction: ScrollDirection,
    show_backdrop: bool,
    show_sidebar: bool,
    custom_prefs: BTreeMap<String, Option<String>>,
}

impl Default for DisplayPrefs {
    fn default() -> Self {
        Self { id: String::new(), client: String::new(), sort_by: "SortName".into(), sort_order: SortOrder::Ascending, remember_indexing: false, remember_sorting: false,
            primary_image_height: 250, primary_image_width: 250, scroll_direction: ScrollDirection::Horizontal, show_backdrop: true, show_sidebar: false, custom_prefs: BTreeMap::new() }
    }
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClientFilter {
    pub client: Option<String>,
}

impl ClientFilter {
    pub fn of(client: &str) -> Self {
        ClientFilter { client: Some(client.into()) }
    }
}

/// `GET /DisplayPreferences/{id}?client=`: a missing `client` is a 400 as Jellyfin's `[Required]`; the stored preferences, or the defaults when none are stored.
pub async fn show_display_preferences(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(filters): Query<ClientFilter>) -> laravel::Result<Json<DisplayPrefs>> {
    let client = filters.client.or_abort(400)?;
    let stored = DisplayPreference::first_where(DisplayPreference::user_id.eq(user.id) & DisplayPreference::key.eq(&id) & DisplayPreference::client.eq(&client)).await?;
    let read = stored.map(|s| serde_json::from_value::<DisplayPrefs>(s.value).inspect_err(|e| tracing::warn!(error = %e, key = %id, "unreadable display preferences, defaults shown")));
    let saved = matches!(read, Some(Ok(_)));
    let mut prefs = read.and_then(Result::ok).unwrap_or_default();
    custom_defaults(&mut prefs.custom_prefs, saved);
    // Jellyfin answers the Guid of the id: itself when it is one, else the MD5 of the text.
    prefs.id = larafin_ids::parse_id(&id).unwrap_or_else(|| larafin_db::name_id::guid(&id)).to_string();
    prefs.client = client;
    Ok(Json(prefs))
}

/// A column Jellyfin stores as sent: a null the client sent stays null, a key it left out becomes empty once saved.
pub(crate) fn stored_or_empty(prefs: &BTreeMap<String, Option<String>>, key: &str, saved: bool) -> Option<String> {
    prefs.get(key).cloned().unwrap_or_else(|| saved.then(String::new))
}

/// The keys Jellyfin keeps in columns, always sent: a new entity's defaults, or the values a save without them leaves.
pub(crate) fn custom_defaults(prefs: &mut BTreeMap<String, Option<String>>, saved: bool) {
    let value = |key: &str| prefs.get(key).cloned().flatten().filter(|v| !v.is_empty());
    let overlay = value("enableNextVideoInfoOverlay").map_or(saved, |v| !v.eq_ignore_ascii_case("false"));
    let chromecast = value("chromecastVersion").filter(|v| v.eq_ignore_ascii_case("unstable")).map_or("stable", |_| "unstable");
    let (forward, back) = if saved { ("15000", "15000") } else { ("30000", "10000") };
    let fixed = [
        ("chromecastVersion", Some(chromecast.to_owned())),
        ("skipForwardLength", Some(value("skipForwardLength").unwrap_or_else(|| forward.into()))),
        ("skipBackLength", Some(value("skipBackLength").unwrap_or_else(|| back.into()))),
        ("enableNextVideoInfoOverlay", Some(if overlay { "True" } else { "False" }.to_owned())),
        ("tvhome", stored_or_empty(prefs, "tvhome", saved)),
        ("dashboardTheme", stored_or_empty(prefs, "dashboardTheme", saved)),
    ];
    for (key, v) in fixed {
        prefs.insert(key.to_owned(), v);
    }
}
