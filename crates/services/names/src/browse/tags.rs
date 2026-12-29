//! The tags of the name lists: the spelling of each clean value Jellyfin shows.

use larafin_db::Item;

/// Jellyfin groups tags by clean value and shows the smallest spelling of each, sorted.
pub fn distinct_tags<'a>(tags: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut found = std::collections::BTreeMap::<String, String>::new();
    for tag in tags {
        found.entry(Item::search_key(tag)).and_modify(|t| if tag < t.as_str() { tag.clone_into(t) }).or_insert_with(|| tag.to_owned());
    }
    let mut tags: Vec<String> = found.into_values().collect();
    tags.sort_unstable();
    tags
}
