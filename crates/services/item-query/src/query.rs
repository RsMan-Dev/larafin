//! The query Jellyfin's `/Items` takes: its parameters, the filters they ask for, and their defaults.
use larafin_defaults::defaults;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[derive(Clone)]
pub struct ItemQuery {
    pub parent_id: Option<String>,
    pub include_item_types: Option<String>,
    pub search_term: Option<String>,
    pub genres: Option<String>,
    pub tags: Option<String>,
    pub ids: Option<String>,
    pub studios: Option<String>,
    pub studio_ids: Option<String>,
    pub is_favorite: Option<bool>,
    pub is_played: Option<bool>,
    pub is_locked: Option<bool>,
    pub filters: Option<String>,
    #[serde(default)]
    pub recursive: Option<bool>,
    pub sort_by: Option<String>,
    pub sort_order: Option<String>,
    #[serde(default)]
    pub start_index: u64,
    pub limit: Option<u64>,
    pub exclude_active_sessions: Option<bool>,
    pub media_types: Option<String>,
    pub exclude_item_types: Option<String>,
    #[serde(default = "defaults::yes")]
    pub group_items: bool,
    pub person_ids: Option<String>,
    pub artist_ids: Option<String>,
    pub album_artist_ids: Option<String>,
    pub contributing_artist_ids: Option<String>,
    pub album_ids: Option<String>,
    pub artists: Option<String>,
    pub audio_languages: Option<String>,
    pub subtitle_languages: Option<String>,
    pub name_starts_with: Option<String>,
    pub name_starts_with_or_greater: Option<String>,
    pub name_less_than: Option<String>,
    pub years: Option<String>,
    pub exclude_item_ids: Option<String>,
    pub ancestor_ids: Option<String>,
    pub parent_index_number: Option<i32>,
    pub index_number: Option<i32>,
    pub is_movie: Option<bool>,
    pub is_series: Option<bool>,
    pub is_missing: Option<bool>,
    pub location_types: Option<String>,
    pub is_hd: Option<bool>,
    #[serde(rename = "is4K")]
    pub is_4k: Option<bool>,
    pub min_width: Option<i32>,
    pub min_height: Option<i32>,
    pub max_width: Option<i32>,
    pub max_height: Option<i32>,
}

/// As the request without parameters: `GroupItems` defaults to true, as its serde default.
impl Default for ItemQuery {
    fn default() -> Self {
        Self { parent_id: None, include_item_types: None, search_term: None, genres: None, tags: None, ids: None, studios: None, studio_ids: None, is_favorite: None, is_played: None, is_locked: None, filters: None, recursive: None,
            sort_by: None, sort_order: None, start_index: 0, limit: None, exclude_active_sessions: None, media_types: None, exclude_item_types: None, group_items: true, person_ids: None, artist_ids: None, album_artist_ids: None,
            contributing_artist_ids: None, album_ids: None, artists: None, audio_languages: None, subtitle_languages: None, name_starts_with: None, name_starts_with_or_greater: None, name_less_than: None,
            years: None, exclude_item_ids: None, ancestor_ids: None, parent_index_number: None, index_number: None, is_movie: None, is_series: None, is_missing: None, location_types: None,
            is_hd: None, is_4k: None, min_width: None, min_height: None, max_width: None, max_height: None }
    }
}

impl ItemQuery {
    /// A query narrowed to item types and media types only.
    pub fn of_kinds(include_item_types: Option<String>, media_types: Option<String>) -> Self {
        Self { include_item_types, media_types, ..Self::default() }
    }

    /// Whether the query narrows the result, as `InternalItemsQuery.HasFilters`; only the criteria this server reads.
    pub fn has_filters(&self) -> bool {
        let some = |v: &Option<String>| v.as_deref().is_some_and(|s| !s.is_empty());
        [&self.search_term, &self.include_item_types, &self.exclude_item_types, &self.genres, &self.tags, &self.studios, &self.studio_ids, &self.person_ids, &self.artist_ids,
            &self.album_artist_ids, &self.contributing_artist_ids, &self.album_ids, &self.artists, &self.audio_languages, &self.subtitle_languages, &self.years,
            &self.exclude_item_ids, &self.media_types, &self.filters]
            .into_iter()
            .any(some)
            || self.is_favorite.is_some() || self.is_played.is_some() || self.is_locked.is_some() || self.is_movie.is_some() || self.is_series.is_some()
            || self.ancestor_ids.is_some() || self.parent_index_number.is_some() || self.index_number.is_some()
            || self.is_missing.is_some() || self.location_types.is_some() || self.is_hd.is_some() || self.is_4k.is_some()
            || self.min_width.is_some() || self.min_height.is_some() || self.max_width.is_some() || self.max_height.is_some()
    }

    /// The favorite flag the query asks for, if any, and the query without it: a favorite is kept on a person, genre or
    /// studio, not on the items they carry, so `conditions` must not see it.
    pub fn take_favorite(&self) -> (Option<bool>, Self) {
        let favorite = self.is_favorite.or(larafin_media_source::csv(self.filters.as_deref().unwrap_or_default()).iter().any(|f| f == "IsFavorite").then_some(true));
        let filters = self.filters.as_deref().map(|f| larafin_media_source::csv(f).into_iter().filter(|t| t != "IsFavorite").collect::<Vec<_>>().join(","));
        (favorite, Self { is_favorite: None, filters, ..self.clone() })
    }
}
