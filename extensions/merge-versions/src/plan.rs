//! The grouping rules without I/O: which items are the same movie or episode, and what one merge call holds.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

/// Most ids in one MergeVersions call.
const MAX_IDS: usize = 50;

/// One item as the listing gives it. Versions merged into a primary are not listed, so a listed item is a primary.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct Item {
    pub id: String,
    pub name: String,
    pub path: Option<String>,
    #[serde(rename = "Type")]
    pub kind: String,
    pub provider_ids: BTreeMap<String, String>,
    pub series_id: Option<String>,
    pub index_number: Option<i64>,
    pub index_number_end: Option<i64>,
    pub parent_index_number: Option<i64>,
    pub media_source_count: Option<u64>,
    pub production_year: Option<i64>,
    pub series_name: Option<String>,
    pub library: String,
}

#[derive(Debug)]
pub struct Group {
    pub key: String,
    pub items: Vec<Item>,
}

/// `tmdb:<id>`, else `imdb:<id>`, from the item's provider ids.
pub fn provider(ids: &BTreeMap<String, String>) -> Option<String> {
    [("Tmdb", "tmdb"), ("Imdb", "imdb")].into_iter().find_map(|(from, to)| ids.get(from).filter(|v| !v.is_empty()).map(|v| format!("{to}:{v}")))
}

/// A movie's provider id, or an episode's series, season and number. None leaves the item alone.
/// `series` maps a series id to its provider id; a series without one is keyed by its id.
pub fn key(item: &Item, series: &BTreeMap<String, String>) -> Option<String> {
    match item.kind.as_str() {
        "Movie" => provider(&item.provider_ids),
        "Episode" if item.index_number_end.is_none() => {
            let id = item.series_id.as_deref()?;
            let show = series.get(id).map_or_else(|| id.to_owned(), String::clone);
            Some(format!("{show}:{}:{}", item.parent_index_number?, item.index_number?))
        }
        _ => None,
    }
}

/// The groups of two or more listed items: a merged item is listed once, so it makes no group.
pub fn groups(items: Vec<Item>, series: &BTreeMap<String, String>) -> Vec<Group> {
    let mut by: BTreeMap<String, Vec<Item>> = BTreeMap::new();
    for item in items {
        if let Some(k) = key(&item, series) {
            by.entry(k).or_default().push(item);
        }
    }
    by.into_iter()
        .filter(|(_, items)| items.len() > 1)
        .map(|(key, mut items)| {
            // Items already holding versions go first, so the merge keeps their primary.
            items.sort_by_key(|i| Reverse(i.media_source_count.is_some_and(|c| c > 1)));
            Group { key, items }
        })
        .collect()
}

/// The ids of one MergeVersions call. shortcut: a group over 50 items merges 50 per run, the next run takes the rest.
pub fn batch(group: &Group) -> Vec<&str> {
    group.items.iter().take(MAX_IDS).map(|i| i.id.as_str()).collect()
}

/// The listed items with several versions whose merge this extension made (`marked`): the ones to split.
pub fn to_split<'a>(items: &'a [Item], marked: &BTreeSet<String>) -> Vec<&'a str> {
    items.iter().filter(|i| i.media_source_count.is_some_and(|c| c > 1) && marked.contains(&i.id)).map(|i| i.id.as_str()).collect()
}

/// A library id as the settings and the API spell it: lowercase, without dashes.
pub fn plain(id: &str) -> String {
    id.replace('-', "").to_ascii_lowercase()
}

/// Whether the library `id` is among the settings' comma-separated ids; an empty list is every library.
pub fn chosen(id: &str, list: &str) -> bool {
    let wanted: Vec<String> = list.split(',').map(str::trim).filter(|s| !s.is_empty()).map(plain).collect();
    wanted.is_empty() || wanted.contains(&plain(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use larafin_sdk::serde_json::{self, Value, json};

    fn items(values: Vec<Value>) -> Vec<Item> {
        values.into_iter().map(|v| serde_json::from_value(v).unwrap()).collect()
    }

    fn ids(groups: &[Group]) -> Vec<(&str, Vec<&str>)> {
        groups.iter().map(|g| (g.key.as_str(), g.items.iter().map(|i| i.id.as_str()).collect())).collect()
    }

    #[test]
    fn movies_by_tmdb_then_imdb() {
        let list = items(vec![
            json!({"Id": "a", "Type": "Movie", "ProviderIds": {"Tmdb": "1", "Imdb": "tt1"}}),
            json!({"Id": "b", "Type": "Movie", "ProviderIds": {"Tmdb": "1"}}),
            json!({"Id": "c", "Type": "Movie", "ProviderIds": {"Imdb": "tt2"}}),
            json!({"Id": "d", "Type": "Movie", "ProviderIds": {"Imdb": "tt2"}}),
            json!({"Id": "e", "Type": "Movie", "ProviderIds": {}}),
        ]);
        let found = groups(list, &BTreeMap::new());
        assert_eq!(ids(&found), vec![("imdb:tt2", vec!["c", "d"]), ("tmdb:1", vec!["a", "b"])]);
    }

    #[test]
    fn episodes_by_series_season_and_number() {
        let series = BTreeMap::from([("s1".to_string(), "tmdb:7".to_string()), ("s2".to_string(), "tmdb:7".to_string())]);
        let list = items(vec![
            json!({"Id": "e1", "Type": "Episode", "SeriesId": "s1", "ParentIndexNumber": 1, "IndexNumber": 2, "Library": "A"}),
            json!({"Id": "e2", "Type": "Episode", "SeriesId": "s2", "ParentIndexNumber": 1, "IndexNumber": 2, "Library": "B"}),
            json!({"Id": "e3", "Type": "Episode", "SeriesId": "s1", "ParentIndexNumber": 1, "IndexNumber": 2, "IndexNumberEnd": 3}),
            json!({"Id": "e4", "Type": "Episode", "SeriesId": "s1", "ParentIndexNumber": 1}),
            json!({"Id": "e5", "Type": "Episode", "ParentIndexNumber": 1, "IndexNumber": 2}),
        ]);
        assert_eq!(ids(&groups(list, &series)), vec![("tmdb:7:1:2", vec!["e1", "e2"])]);
    }

    #[test]
    fn a_merged_item_alone_makes_no_group() {
        let list = items(vec![json!({"Id": "m", "Type": "Movie", "ProviderIds": {"Tmdb": "9"}, "MediaSourceCount": 2})]);
        assert!(groups(list, &BTreeMap::new()).is_empty());
    }

    #[test]
    fn an_unmerged_item_joins_a_merged_one_first() {
        let list = items(vec![
            json!({"Id": "n", "Type": "Movie", "ProviderIds": {"Tmdb": "9"}}),
            json!({"Id": "m", "Type": "Movie", "ProviderIds": {"Tmdb": "9"}, "MediaSourceCount": 2}),
        ]);
        assert_eq!(ids(&groups(list, &BTreeMap::new())), vec![("tmdb:9", vec!["m", "n"])]);
    }

    #[test]
    fn a_merge_takes_at_most_fifty_ids() {
        let list = items((0..51).map(|i| json!({"Id": i.to_string(), "Type": "Movie", "ProviderIds": {"Tmdb": "1"}})).collect());
        let found = groups(list, &BTreeMap::new());
        assert_eq!(batch(&found[0]).len(), 50);
    }

    #[test]
    fn only_marked_items_with_versions_are_split() {
        let list = items(vec![
            json!({"Id": "a", "MediaSourceCount": 2}),
            json!({"Id": "b", "MediaSourceCount": 2}),
            json!({"Id": "c", "MediaSourceCount": 1}),
            json!({"Id": "d"}),
        ]);
        let marked = BTreeSet::from(["a".to_string(), "c".to_string(), "d".to_string()]);
        assert_eq!(to_split(&list, &marked), vec!["a"]);
    }

    #[test]
    fn library_choice() {
        assert!(chosen("0AB-cd", ""));
        assert!(chosen("0ab-cd", "0abcd"));
        assert!(!chosen("0ab-cd", "ffff"));
    }
}
