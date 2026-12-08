//! Jellyfin's XML settings, API keys and display preferences, as larafin keeps them.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use laravel::db::{self, Values, values};
use laravel::model::create;
use laravel::str::Uuid;
use serde_json::{Map, Number, Value};

use super::{created, instant, now, read};
use crate::models::{Device, User};
use crate::xml::{Node, tree};

/// Each `*.xml` of Jellyfin's settings folder as the dashboard section of the same name.
pub(super) async fn sections(dir: &Path) -> laravel::Result<Vec<(String, Value)>> {
    let config = laravel::config();
    let server = config.section::<crate::config::server::Server>();
    let mut out = Vec::new();
    let Ok(mut entries) = tokio::fs::read_dir(dir).await else { return Ok(out) };
    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        let Some(key) = path.file_stem().and_then(|s| s.to_str()).filter(|_| path.extension().is_some_and(|e| e == "xml")) else { continue };
        let Some(root) = tree(&tokio::fs::read_to_string(&path).await?) else { continue };
        let key = key.to_ascii_lowercase();
        out.push((key.clone(), xml_value(&root, Some(&crate::jellyfin::api::dashboard::defaults(&key, &server)))));
    }
    Ok(out)
}

/// An XmlSerializer element as JSON, typed after `default` (Jellyfin's defaults for that key) when there is one.
pub(super) fn xml_value(node: &Node, default: Option<&Value>) -> Value {
    if node.attr("xsi:nil") == Some("true") {
        return Value::Null;
    }
    match default {
        Some(Value::Bool(_)) => Value::Bool(node.text.trim() == "true"),
        Some(Value::Number(_)) => number(&node.text),
        Some(Value::Array(d)) => Value::Array(node.kids.iter().map(|k| xml_value(k, d.first())).collect()),
        Some(Value::Object(d)) => object(node, Some(d)),
        // `<X />` is an empty list or an empty text alike; null reads as either.
        _ if node.kids.is_empty() && node.text.is_empty() => Value::Null,
        _ if node.kids.is_empty() => leaf(node),
        _ if list_like(node) => Value::Array(node.kids.iter().map(|k| xml_value(k, None)).collect()),
        _ => object(node, None),
    }
}

fn object(node: &Node, default: Option<&Map<String, Value>>) -> Value {
    Value::Object(node.kids.iter().map(|k| (k.name.clone(), xml_value(k, default.and_then(|d| d.get(&k.name))))).collect())
}

fn number(text: &str) -> Value {
    serde_json::from_str::<Number>(text.trim()).map_or_else(|_| Value::String(text.to_owned()), Value::Number)
}

/// Without a default: `<int>` items and plain integers are numbers, `true`/`false` booleans, the rest text.
fn leaf(node: &Node) -> Value {
    let integer = |t: &str| t.strip_prefix('-').unwrap_or(t).bytes().all(|c| c.is_ascii_digit()) && !t.is_empty() && (t.len() == 1 || !t.starts_with('0'));
    match (node.name.as_str(), node.text.trim()) {
        ("int" | "long" | "double", t) => number(t),
        (_, t) if integer(t) => number(t),
        (_, "true") => Value::Bool(true),
        (_, "false") => Value::Bool(false),
        _ => Value::String(node.text.clone()),
    }
}

/// `<string>`-style item lists, or several children of one name.
fn list_like(node: &Node) -> bool {
    let first = &node.kids[0].name;
    // XmlSerializer names a list's items after their type: `<TypeOptions><TypeOptions>` is a list even with one item.
    node.kids.iter().all(|k| &k.name == first) && (node.kids.len() > 1 || first.starts_with(|c: char| c.is_ascii_lowercase()) || *first == node.name)
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct KeyRow {
    Name: String,
    AccessToken: String,
    DateLastActivity: String,
    DateCreated: String,
}

/// Jellyfin's API keys, held by the first administrator as `POST /Auth/Keys` does.
pub(super) async fn api_keys() -> laravel::Result<u64> {
    let Some(owner) = User::first_where(User::is_admin.eq(true)).await? else { return Ok(0) };
    let keys: Vec<KeyRow> = read("ApiKeys").await?;
    for k in &keys {
        let short: String = k.AccessToken.chars().take(8).collect();
        create!(Device { user_id: owner.id, access_token: crate::jellyfin::auth::hash(&k.AccessToken), device_id: format!("api-key-{short}"), device_name: &k.Name, app_name: &k.Name, app_version: "", api_key: k.AccessToken.clone(), last_activity_at: instant(&k.DateLastActivity), created_at: created(Some(&k.DateCreated)) }).await?;
    }
    Ok(keys.len() as u64)
}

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

pub(crate) const HOME_SECTIONS: [&str; 10] = ["none", "smalllibrarytiles", "librarybuttons", "activerecordings", "resume", "resumeaudio", "latestmedia", "nextup", "livetv", "resumebook"];
pub(crate) const INDEXING: [&str; 3] = ["PremiereDate", "ProductionYear", "CommunityRating"];

#[derive(Default)]
struct Prefs {
    fields: Map<String, Value>,
    custom: BTreeMap<String, Option<String>>,
}

/// The three tables Jellyfin splits a `DisplayPreferencesDto` into, joined back per (user, id, client).
pub(super) async fn display_preferences(users: &HashSet<Uuid>) -> laravel::Result<Vec<Values>> {
    let mut all: HashMap<(Uuid, Uuid, String), Prefs> = HashMap::new();
    let homes: Vec<HomeRow> = read("HomeSection").await?;
    for p in read::<PrefRow>("DisplayPreferences").await? {
        let e = all.entry((p.UserId, p.ItemId, p.Client)).or_default();
        e.fields.insert("show_sidebar".into(), Value::Bool(p.ShowSidebar != 0));
        e.fields.insert("show_backdrop".into(), Value::Bool(p.ShowBackdrop != 0));
        e.fields.insert("scroll_direction".into(), (if p.ScrollDirection == 1 { "Vertical" } else { "Horizontal" }).into());
        if let Some(i) = p.IndexBy.and_then(|i| INDEXING.get(usize::try_from(i).ok()?)) {
            e.fields.insert("index_by".into(), (*i).into());
        }
        let custom = [
            ("chromecastVersion", Some(if p.ChromecastVersion == 1 { "unstable" } else { "stable" }.to_owned())),
            ("skipForwardLength", Some(p.SkipForwardLength.to_string())),
            ("skipBackLength", Some(p.SkipBackwardLength.to_string())),
            ("enableNextVideoInfoOverlay", Some(if p.EnableNextVideoInfoOverlay != 0 { "True" } else { "False" }.to_owned())),
            ("tvhome", p.TvHome),
            ("dashboardTheme", p.DashboardTheme),
        ];
        e.custom.extend(custom.into_iter().map(|(k, v)| (k.to_owned(), v)));
        for h in homes.iter().filter(|h| h.DisplayPreferencesId == p.Id) {
            let kind = HOME_SECTIONS.get(usize::try_from(h.Type).unwrap_or(0)).copied().unwrap_or("none");
            e.custom.insert(format!("homesection{}", h.Order), Some(kind.to_owned()));
        }
    }
    for p in read::<ItemPrefRow>("ItemDisplayPreferences").await? {
        let e = all.entry((p.UserId, p.ItemId, p.Client)).or_default();
        e.fields.insert("sort_by".into(), p.SortBy.into());
        e.fields.insert("sort_order".into(), (if p.SortOrder == 1 { "Descending" } else { "Ascending" }).into());
        e.fields.insert("remember_indexing".into(), Value::Bool(p.RememberIndexing != 0));
        e.fields.insert("remember_sorting".into(), Value::Bool(p.RememberSorting != 0));
        if let Some(i) = p.IndexBy.and_then(|i| INDEXING.get(usize::try_from(i).ok()?)) {
            e.fields.insert("index_by".into(), (*i).into());
        }
    }
    for c in read::<CustomRow>("CustomItemDisplayPreferences").await? {
        all.entry((c.UserId, c.ItemId, c.Client)).or_default().custom.insert(c.Key, c.Value);
    }
    let settings = crate::jellyfin::name_id::guid("usersettings");
    Ok(all
        .into_iter()
        .filter(|((user, ..), _)| users.contains(user))
        .map(|((user, item, client), mut p)| {
            p.fields.insert("custom_prefs".into(), serde_json::to_value(&p.custom).expect("strings serialize"));
            // The client sends the text id; Jellyfin keeps its MD5, so only `usersettings` can be named back.
            let key = if item == settings { "usersettings".to_owned() } else { item.simple().to_string() };
            values! { user_id: user, key: key, client: client, value: db::Json(Value::Object(p.fields)), created_at: now(), updated_at: now() }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_takes_the_types_of_the_defaults() {
        let xml = r#"<ServerConfiguration xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><ServerName>rt</ServerName><QuickConnectAvailable>true</QuickConnectAvailable><LibraryMonitorDelay>60</LibraryMonitorDelay><CodecsUsed /><SortRemoveWords><string>the</string><string>a</string></SortRemoveWords><CachePath xsi:nil="true" /><Extra>12</Extra></ServerConfiguration>"#;
        let default: Value = serde_json::from_str(r#"{"ServerName":"","QuickConnectAvailable":false,"LibraryMonitorDelay":0,"CodecsUsed":[""],"SortRemoveWords":[""]}"#).unwrap();
        let value = xml_value(&tree(xml).unwrap(), Some(&default));
        let want: Value = serde_json::from_str(r#"{"ServerName":"rt","QuickConnectAvailable":true,"LibraryMonitorDelay":60,"CodecsUsed":[],"SortRemoveWords":["the","a"],"CachePath":null,"Extra":12}"#).unwrap();
        assert_eq!(value, want);
    }

    #[test]
    fn a_single_item_named_after_its_list_is_a_list() {
        let xml = "<LibraryOptions><TypeOptions><TypeOptions><Type>Movie</Type><MetadataFetchers><string>TheMovieDb</string></MetadataFetchers></TypeOptions></TypeOptions></LibraryOptions>";
        let defaults = serde_json::to_value(crate::jellyfin::configuration::LibraryOptions::default()).unwrap();
        let value = xml_value(&tree(xml).unwrap(), Some(&defaults));
        assert_eq!(value["TypeOptions"][0]["Type"], "Movie");
        serde_json::from_value::<crate::jellyfin::configuration::LibraryOptions>(value).unwrap();
    }
}
