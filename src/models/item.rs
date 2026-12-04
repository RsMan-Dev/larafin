use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};

use laravel::config::app::App;
use laravel::config::filesystems::{DiskConfig, Filesystems};
use laravel::db::{self, col};

use laravel::model::{BelongsTo, BelongsToMany, Changes, Draft, Hooks, join_row, model};
use laravel::prelude::*;
use laravel::storage;
use laravel::str::{Str, Uuid};
use laravel::time::Timestamp;
use laravel::time::civil::Date;

use crate::models::{Genre, Image, Library, Person, Stored, User};

#[model(searchable, hooks)]
pub struct Item {
    pub id: Uuid,
    pub library_id: Option<Uuid>,
    pub parent_id: Option<Uuid>,
    pub series_id: Option<Uuid>,
    pub kind: String,
    pub name: String,
    /// `name` lowercased without diacritics, kept by the hooks: what a search term is matched against.
    #[search]
    #[default]
    pub search_name: String,
    pub sort_name: String,
    #[search]
    pub original_title: Option<String>,
    pub original_language: Option<String>,
    pub overview: Option<String>,
    pub tagline: Option<String>,
    #[serde(skip)]
    pub path: Option<String>,
    pub year: Option<i32>,
    pub premiere_date: Option<Date>,
    pub end_date: Option<Date>,
    pub status: Option<String>,
    pub index_number: Option<i32>,
    pub parent_index_number: Option<i32>,
    pub runtime_seconds: Option<i32>,
    pub community_rating: Option<f64>,
    pub critic_rating: Option<f64>,
    pub official_rating: Option<String>,
    pub size: Option<i64>,
    pub studios: Option<db::Json<Vec<String>>>,
    pub tags: Option<db::Json<Vec<String>>>,
    /// `tags` through `clean_value`, kept by the hooks: what blocked and allowed tags are matched against.
    #[serde(skip)]
    pub clean_tags: Option<db::Json<Vec<String>>>,
    pub provider_ids: Option<db::Json<BTreeMap<String, String>>>,
    #[serde(skip)]
    pub images: Option<db::Json<Vec<Image>>>,
    #[serde(skip)]
    pub media: Option<Stored>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    /// A playlist anyone may read, not only those it is shared with.
    #[default]
    pub open_access: bool,
    /// Set on the other files of a movie merged with it (`POST /Videos/MergeVersions`).
    #[default]
    pub primary_version_id: Option<Uuid>,
    /// The artists of a track, or of an album (music libraries only).
    #[default]
    pub artists: Option<db::Json<Vec<String>>>,

    #[belongs_to]
    pub library: BelongsTo<Option<Library>>,
    #[belongs_to_many]
    pub genres: BelongsToMany<Genre>,
    #[belongs_to_many]
    pub people: BelongsToMany<Person, ItemPerson>,
    /// A BoxSet's movies.
    #[belongs_to_many(table = "collection_item", foreign_join_key = "collection_id", related_join_key = "item_id")]
    pub members: BelongsToMany<Item>,
}

#[join_row]
pub struct ItemPerson {
    pub kind: String,
    pub role: Option<String>,
    #[default]
    pub position: i32,
}

impl laravel::search::Searchable for Item {}

impl Hooks for Item {
    async fn creating(item: &mut Draft<Self>) -> laravel::Result<()> {
        if let Some(key) = item.get(Item::name).map(|name| Item::search_key(&name)) {
            item.set(Item::search_name, key);
        }
        if let Some(Some(tags)) = item.get(Item::tags) {
            item.set(Item::clean_tags, Some(Item::clean_tags_of(&tags)));
        }
        Ok(())
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        if changes.has(Item::name) {
            self.search_name = Item::search_key(&self.name);
        }
        if changes.has(Item::tags) {
            self.clean_tags = self.tags.as_ref().map(|tags| Item::clean_tags_of(tags));
        }
        Ok(())
    }
}

impl Item {
    /// Lowercase with Latin diacritics removed, as Jellyfin's `RemoveDiacritics().ToLowerInvariant()`; other scripts stay as they are.
    pub fn search_key(text: &str) -> String {
        Self::remove_diacritics(text.trim()).to_lowercase()
    }

    /// Latin diacritics removed, case kept: Jellyfin's `RemoveDiacritics()`.
    pub fn remove_diacritics(text: &str) -> String {
        let latin = |c: &char| ('\u{c0}'..='\u{24f}').contains(c) || ('\u{1e00}'..='\u{1eff}').contains(c);
        text.chars().map(|c| if latin(&c) { c.to_string().ascii() } else { c.to_string() }).collect()
    }

    /// Jellyfin's `GetCleanValue`: no diacritics, lowercase, anything but letters and digits a space, spaces collapsed.
    pub fn clean_value(text: &str) -> String {
        let key: String = Item::search_key(text).chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
        key.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    /// `tags` as `clean_value` reads them.
    pub fn clean_tags_of(tags: &[String]) -> db::Json<Vec<String>> {
        db::Json(tags.iter().map(|t| Item::clean_value(t)).collect())
    }

    /// Per show the user watched, most recent first: the first unplayed episode after the last played one.
    /// `library` and `cutoff` keep the shows of one library and those watched since then, as Jellyfin.
    pub async fn next_up(user: &User, series: Option<Uuid>, library: Option<Uuid>, cutoff: Option<Timestamp>) -> laravel::Result<Vec<Item>> {
        let history = || {
            db::table("user_item")
                .join("items", col("items.id").eq(col("user_item.item_id")))
                .filter(col("user_item.user_id").eq(user.id) & col("items.kind").eq("Episode"))
                .when_some(library, |q, id| q.filter(col("items.library_id").eq(id)))
        };
        let sqlite = db::default_connection()?.driver() == db::Driver::Sqlite;
        // SQLite plans the per-show OR again at every call (STAT4) and loses more than the rows it spares: it reads the whole history.
        let (mut shows, last) = if sqlite { (Vec::new(), HashMap::new()) } else { Self::watched(history(), series).await? };
        if !sqlite && shows.is_empty() {
            return Ok(Vec::new());
        }
        // Holds for the episodes of the shows from their last played one on; a last one without numbers keeps the whole show.
        let ahead = || {
            shows.iter().map(|(show, _)| match last.get(show) {
                Some(&(Some(season), Some(number))) => col("items.series_id").eq(*show)
                    & (col("items.parent_index_number").gt(season) | (col("items.parent_index_number").eq(season) & (col("items.index_number").ge(number) | col("items.index_number").is_null()))),
                _ => col("items.series_id").eq(*show),
            })
            .reduce(|a, b| a | b)
        };
        let (rows_scope, episodes_scope) = (ahead(), ahead());
        // Tuple of five columns: the model query selects one column or whole rows.
        let rows: Vec<(Uuid, bool, Option<Timestamp>, Option<Uuid>, Option<Uuid>)> = history()
            .select(["user_item.item_id", "user_item.played", "user_item.last_played_at", "items.primary_version_id", "items.series_id"])
            .filter(col("user_item.played").eq(true) | !col("user_item.last_played_at").is_null())
            .when_some(rows_scope, |q, c| q.filter(c))
            .get()
            .await?;
        let mut played: HashMap<Uuid, Option<Timestamp>> = HashMap::new();
        let mut started: HashMap<Uuid, Timestamp> = HashMap::new();
        let mut recent: HashMap<Uuid, Timestamp> = HashMap::new();
        for (id, was_played, last_played_at, primary, show) in rows {
            // A play recorded on an alternate version counts for its primary episode.
            let primary = primary.unwrap_or(id);
            if was_played {
                let at = played.entry(primary).or_default();
                *at = (*at).max(last_played_at);
            }
            if let Some(at) = last_played_at {
                started.entry(primary).and_modify(|t| *t = (*t).max(at)).or_insert(at);
                if let Some(show) = show {
                    recent.entry(show).and_modify(|t| *t = (*t).max(at)).or_insert(at);
                }
            }
        }
        if sqlite {
            shows = recent.into_iter().filter(|(s, _)| series.is_none_or(|id| id == *s)).collect();
        }
        shows.retain(|(_, at)| cutoff.is_none_or(|c| *at >= c));
        if shows.is_empty() {
            return Ok(Vec::new());
        }
        shows.sort_by(|a, b| b.1.cmp(&a.1));
        let ids: Vec<Uuid> = shows.iter().map(|(id, _)| *id).collect();
        let scope = if sqlite { Some(col("items.series_id").is_in(ids)) } else { episodes_scope };
        let mut by_series: HashMap<Uuid, Vec<(Uuid, Option<i32>, Option<i32>, String)>> = HashMap::new();
        // Tuple of five columns: the model query selects one column or whole rows.
        let episodes: Vec<(Uuid, Option<Uuid>, Option<i32>, Option<i32>, String)> = db::table("items")
            .select(["id", "series_id", "parent_index_number", "index_number", "sort_name"])
            .when_some(scope, |q, c| q.filter(c))
            .filter(col("kind").eq("Episode"))
            .filter(col("primary_version_id").is_null())
            // Like Jellyfin's `!= 0`: an episode without a season number is kept, specials are not.
            .filter(col("parent_index_number").is_null() | col("parent_index_number").ne(0))
            .get()
            .await?;
        for (episode, series, season, number, name) in episodes {
            by_series.entry(series.unwrap_or_default()).or_default().push((episode, season, number, name));
        }
        let next: Vec<Uuid> = shows
            .iter()
            .filter_map(|(series, _)| {
                let mut episodes = by_series.remove(series)?;
                // Equal numbers (none, or a duplicate): an episode begun comes first, the latest one, then by name.
                episodes.sort_by_cached_key(|(id, season, number, name)| {
                    let begun = !played.contains_key(id) && started.contains_key(id);
                    (*season, *number, !begun, Reverse(started.get(id).copied()), name.clone())
                });
                // Like Jellyfin, a last watched episode without numbers gives no position: the first unplayed one counts.
                let after = match episodes.iter().rposition(|(id, ..)| played.contains_key(id)) {
                    Some(last) if episodes[last].1.is_some() && episodes[last].2.is_some() => last + 1,
                    _ => 0,
                };
                episodes.into_iter().skip(after).map(|(id, ..)| id).find(|e| !played.contains_key(e))
            })
            .collect();
        let mut loaded: HashMap<Uuid, Item> = Item::query().filter(Item::id.is_in(&next)).get().await?.into_iter().map(|i| (i.id, i)).collect();
        Ok(next.iter().filter_map(|id| loaded.remove(id)).collect())
    }

    /// The shows the user made progress in, most recent first, with the season and number of each one's last played episode.
    async fn watched(history: db::Builder, series: Option<Uuid>) -> laravel::Result<(Vec<(Uuid, Timestamp)>, HashMap<Uuid, (Option<i32>, Option<i32>)>)> {
        let groups: Vec<(Uuid, Option<i32>, bool, Option<Timestamp>, Option<i32>)> = history
            .select(("items.series_id", "items.parent_index_number", "user_item.played", col("user_item.last_played_at").max().alias("recent"), col("items.index_number").max().alias("number")))
            .filter(col("user_item.played").eq(true) | !col("user_item.last_played_at").is_null())
            .filter(!col("items.series_id").is_null())
            .when_some(series, |q, id| q.filter(col("items.series_id").eq(id)))
            .group_by(["items.series_id", "items.parent_index_number", "user_item.played"])
            .get()
            .await?;
        let mut recent: HashMap<Uuid, Timestamp> = HashMap::new();
        let mut last: HashMap<Uuid, (Option<i32>, Option<i32>)> = HashMap::new();
        for (show, season, played, at, number) in groups {
            // Any progress, even an unfinished episode, makes its show recent; specials don't place the next episode.
            if let Some(at) = at {
                recent.entry(show).and_modify(|t| *t = (*t).max(at)).or_insert(at);
            }
            if played && season != Some(0) {
                last.entry(show).and_modify(|l| *l = (*l).max((season, number))).or_insert((season, number));
            }
        }
        Ok((recent.into_iter().collect(), last))
    }

    /// The file on this server, for tools such as ffmpeg that need a path.
    pub fn local_path(&self) -> laravel::Result<PathBuf> {
        media_file(self.path.as_deref().or_abort(404)?)
    }

    /// The codec of the first `kind` stream ("Video", "Audio"), or "" when there is none.
    pub fn codec(&self, kind: &str) -> &str {
        self.media.iter().flat_map(|m| &m.streams).find(|s| s.kind == kind).and_then(|s| s.codec.as_deref()).unwrap_or("")
    }

    /// Whether a browser plays the file as stored: MP4 or WebM with codecs every browser decodes.
    pub fn browser_playable(&self) -> bool {
        let codec = |kind| self.codec(kind);
        if self.kind == "Audio" {
            return matches!(self.media.as_ref().and_then(|m| m.container.as_deref()), Some("mp3" | "flac" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "wav" | "webm"));
        }
        match self.media.as_ref().and_then(|m| m.container.as_deref()) {
            Some("mp4" | "m4v") => codec("Video") == "h264" && matches!(codec("Audio"), "aac" | "mp3" | ""),
            Some("webm") => matches!(codec("Video"), "vp8" | "vp9" | "av1") && matches!(codec("Audio"), "opus" | "vorbis" | ""),
            _ => false,
        }
    }

    /// The file as stored, with byte ranges for seeking.
    pub fn stream(&self) -> laravel::Result<Response> {
        let path = self.path.as_deref().or_abort(404)?;
        let content_type = match self.media.as_ref().and_then(|m| m.container.as_deref()) {
            Some("mkv") => "video/x-matroska",
            Some("mp4" | "m4v") => "video/mp4",
            Some("webm") => "video/webm",
            Some("avi") => "video/x-msvideo",
            _ => "application/octet-stream",
        };
        Ok(storage::disk("media")?.response(path)?.content_type(content_type).into_response())
    }
}

/// The file behind an item path on the `media` disk; a path with `..` is a 404.
pub fn media_file(path: &str) -> laravel::Result<PathBuf> {
    disk_file("media", path)
}

/// The absolute path of a file on a local disk, for programs like ffmpeg that need one.
pub fn disk_file(disk: &str, path: &str) -> laravel::Result<PathBuf> {
    let path = Some(path).filter(|p| !Path::new(p).components().any(|c| c == Component::ParentDir)).or_abort(404)?;
    let config = laravel::config();
    let Some(DiskConfig::Local(disk)) = config.section::<Filesystems>().disks.get(disk) else {
        return Err(laravel::abort(500));
    };
    Ok(config.section::<App>().base_path.join(&disk.root).join(path.trim_start_matches('/')))
}
