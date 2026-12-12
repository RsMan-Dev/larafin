use std::collections::BTreeSet;

use laravel::search;
use laravel::str::Uuid;
use laravel::time::civil::Date;

use crate::models::{Item, Person, UserItem};

/// Meilisearch matches whole words and prefixes, so each word's suffixes are indexed for a term inside a word.
pub(crate) fn suffixes(key: &str) -> String {
    let words: BTreeSet<&str> = key
        .split_whitespace()
        .flat_map(|word| word.char_indices().skip(1).map(move |(at, _)| &word[at..]))
        .filter(|suffix| suffix.chars().count() >= 3)
        .collect();
    words.into_iter().collect::<Vec<_>>().join(" ")
}

/// The code of the first character, 0 for an empty name: the search engine compares it with `initial`, a number.
pub(crate) fn initial_code(sort_name: &str) -> i64 {
    sort_name.chars().next().map_or(0, |c| i64::from(u32::from(c)))
}

/// The marks of `Item` move here: a model with a search document carries none.
#[derive(search::Document)]
pub(crate) struct ItemDocument {
    #[search(filterable)]
    library_id: Option<Uuid>,
    #[search(filterable)]
    parent_id: Option<Uuid>,
    #[search(filterable)]
    series_id: Option<Uuid>,
    #[search(filterable)]
    kind: String,
    #[search]
    search_name: String,
    #[search(text, sortable)]
    sort_name: String,
    #[search]
    original_title: Option<String>,
    #[search]
    alternative_titles: String,
    #[search(filterable, sortable)]
    year: Option<i32>,
    /// `created_at` to the microsecond, as SQL orders: the engine keeps a timestamp to the second.
    #[search(sortable)]
    created_micros: i64,
    #[search(filterable, sortable)]
    premiere_date: Option<Date>,
    #[search(sortable)]
    community_rating: Option<f64>,
    #[search(sortable)]
    critic_rating: Option<f64>,
    #[search(filterable, sortable)]
    official_rating: Option<String>,
    #[search(sortable)]
    runtime_seconds: Option<i32>,
    #[search(sortable)]
    duration_ticks: Option<i64>,
    #[search(sortable)]
    index_number: Option<i32>,
    #[search(sortable)]
    parent_index_number: Option<i32>,
    #[search(filterable)]
    lock_data: bool,
    #[search(filterable)]
    open_access: bool,
    #[search(filterable)]
    primary_version_id: Option<Uuid>,
    #[search(filterable)]
    owner_id: Option<Uuid>,
    #[search]
    suffixes: String,
    #[search(filterable)]
    initial: i64,
    #[search(filterable)]
    studios: Vec<String>,
    #[search(filterable)]
    clean_tags: Vec<String>,
    #[search(filterable)]
    inherited_rating_value: Option<i32>,
    #[search(filterable)]
    inherited_rating_sub_value: Option<i32>,
    #[search(filterable)]
    inherited_tags: Vec<String>,
    #[search(filterable)]
    audio_languages: Vec<String>,
    #[search(filterable)]
    subtitle_languages: Vec<String>,
    #[search(filterable)]
    contained_audio_languages: Vec<String>,
    #[search(filterable)]
    contained_subtitle_languages: Vec<String>,
    #[search(filterable)]
    members_rating_value: Option<i32>,
    #[search(filterable)]
    members_rating_sub_value: Option<i32>,
    #[search(filterable)]
    member_library_ids: Option<Vec<String>>,
    #[search(filterable)]
    tags: Vec<String>,
    #[search(filterable)]
    artists: Vec<String>,
    #[search(filterable)]
    genres: Vec<String>,
    #[search(filterable)]
    people: Vec<Uuid>,
    #[search(filterable)]
    album_artists: Vec<String>,
    #[search(filterable)]
    collections: Vec<Uuid>,
    #[search(filterable)]
    played_by: Vec<Uuid>,
    #[search(filterable)]
    favorite_of: Vec<Uuid>,
    #[search(filterable)]
    resumable_for: Vec<Uuid>,
    #[search(filterable)]
    playlists: Vec<Uuid>,
}

/// An album's own album artists, else its artists: what the album's tracks inherit.
fn album_artists_of(album: &Item) -> Vec<String> {
    album.album_artist_list.as_deref().or(album.artists.as_deref()).cloned().unwrap_or_default()
}

impl From<&Item> for ItemDocument {
    fn from(item: &Item) -> Self {
        Self {
            library_id: item.library_id,
            parent_id: item.parent_id,
            series_id: item.series_id,
            kind: item.kind.clone(),
            search_name: item.search_name.clone(),
            sort_name: item.sort_name.clone(),
            original_title: item.original_title.clone(),
            alternative_titles: alternative_titles(item),
            year: item.year,
            created_micros: item.created_at.as_microsecond(),
            premiere_date: item.premiere_date,
            community_rating: item.community_rating,
            critic_rating: item.critic_rating,
            official_rating: item.official_rating.clone(),
            runtime_seconds: item.runtime_seconds,
            duration_ticks: item.duration_ticks,
            index_number: item.index_number,
            parent_index_number: item.parent_index_number,
            lock_data: item.lock_data,
            open_access: item.open_access,
            primary_version_id: item.primary_version_id,
            owner_id: item.owner_id,
            // The database engine matches the original title by substring too.
            suffixes: suffixes(&format!("{} {} {}", item.search_name, item.original_title.as_deref().map(Item::search_key).unwrap_or_default(), alternative_titles(item))),
            initial: initial_code(&item.sort_name),
            studios: item.studios.as_deref().cloned().unwrap_or_default(),
            clean_tags: item.clean_tags.as_deref().cloned().unwrap_or_default(),
            inherited_rating_value: item.inherited_rating_value,
            inherited_rating_sub_value: item.inherited_rating_sub_value,
            inherited_tags: item.inherited_tags.as_deref().cloned().unwrap_or_default(),
            audio_languages: item.audio_languages.as_deref().cloned().unwrap_or_default(),
            subtitle_languages: item.subtitle_languages.as_deref().cloned().unwrap_or_default(),
            contained_audio_languages: item.contained_audio_languages.as_deref().cloned().unwrap_or_default(),
            contained_subtitle_languages: item.contained_subtitle_languages.as_deref().cloned().unwrap_or_default(),
            members_rating_value: item.members_rating_value,
            members_rating_sub_value: item.members_rating_sub_value,
            member_library_ids: item.member_library_ids.as_deref().cloned(),
            tags: item.tags.as_deref().cloned().unwrap_or_default(),
            artists: item.artists.as_deref().cloned().unwrap_or_default(),
            // The relations are read as loaded by `Item::indexed`; an unloaded one gives no names.
            genres: item.genres.try_loaded().into_iter().flatten().map(|genre| genre.name.clone()).collect(),
            people: item.people.try_loaded().into_iter().flatten().map(|person| person.id).collect(),
            album_artists: album_artists(item),
            collections: item.collections.try_loaded().into_iter().flatten().map(|set| set.id).collect(),
            played_by: user_rows(item).filter(|row| row.played).map(|row| row.user_id).collect(),
            favorite_of: user_rows(item).filter(|row| row.is_favorite).map(|row| row.user_id).collect(),
            resumable_for: user_rows(item).filter(|row| row.position_ms > 0).map(|row| row.user_id).collect(),
            playlists: item.playlist_entries.try_loaded().into_iter().flatten().map(|entry| entry.playlist_id).collect(),
        }
    }
}

/// The users' rows of an item, as `Item::indexed` loads them.
fn user_rows(item: &Item) -> impl Iterator<Item = &UserItem> {
    item.user_items.try_loaded().into_iter().flatten()
}

/// The alternative titles through `search_key`, joined by spaces: what a search term is matched against.
fn alternative_titles(item: &Item) -> String {
    item.alternative_titles.as_deref().into_iter().flatten().map(|t| Item::search_key(t)).collect::<Vec<_>>().join(" ")
}

/// An album's artists, and an album's tracks' artists: the album's own, and its album's for a track.
fn album_artists(item: &Item) -> Vec<String> {
    let own = if item.kind == "MusicAlbum" { album_artists_of(item) } else { Vec::new() };
    let parent = item.parent.try_loaded().and_then(|parent| parent.as_ref()).filter(|parent| parent.kind == "MusicAlbum");
    own.into_iter().chain(parent.map(album_artists_of).unwrap_or_default()).collect()
}

#[derive(search::Document)]
pub(crate) struct PersonDocument {
    #[search]
    name: String,
    #[search]
    suffixes: String,
}

impl From<&Person> for PersonDocument {
    fn from(person: &Person) -> Self {
        Self {
            name: person.name.clone(),
            suffixes: suffixes(&person.search_name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{initial_code, suffixes};

    #[test]
    fn suffixes_index_the_word_ends() {
        let s = suffixes("neneh superstar");
        for part in ["uperstar", "perstar", "erstar", "rstar", "star", "tar", "eneh", "neh"] {
            assert!(s.split(' ').any(|w| w == part), "{part} missing from {s:?}");
        }
        for part in ["superstar", "neneh", "ar"] {
            assert!(!s.split(' ').any(|w| w == part), "{part} should not be in {s:?}");
        }
        assert_eq!(suffixes("the"), "");
        assert_eq!(suffixes(""), "");
        assert_eq!(suffixes("été"), "");
        assert_eq!(suffixes("aaaa aaa"), "aaa");
    }

    #[test]
    fn initial_is_the_first_character_code() {
        assert_eq!(initial_code("sarah"), 's' as i64);
        assert_eq!(initial_code("été"), 'é' as i64);
        assert_eq!(initial_code(""), 0);
    }
}
