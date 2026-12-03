use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use laravel::config::app::App;
use laravel::config::filesystems::{DiskConfig, Filesystems};
use laravel::db::{self, col};

use laravel::model::{BelongsTo, BelongsToMany, join_row, model};
use laravel::prelude::*;
use laravel::storage;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use laravel::time::civil::Date;

use crate::models::{Genre, Library, Person, User, UserItem};

#[model]
pub struct Item {
    pub id: Uuid,
    pub library_id: Option<Uuid>,
    pub parent_id: Option<Uuid>,
    pub series_id: Option<Uuid>,
    pub kind: String,
    pub name: String,
    pub sort_name: String,
    pub original_title: Option<String>,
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
    pub studios: Option<serde_json::Value>,
    pub tags: Option<serde_json::Value>,
    pub provider_ids: Option<serde_json::Value>,
    #[serde(skip)]
    pub images: Option<serde_json::Value>,
    #[serde(skip)]
    pub media: Option<serde_json::Value>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    /// A playlist anyone may read, not only those it is shared with.
    #[default]
    pub open_access: bool,
    /// Set on the other files of a movie merged with it (`POST /Videos/MergeVersions`).
    #[default]
    pub primary_version_id: Option<Uuid>,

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

impl Item {
    /// Per show the user watched, most recent first: the first unplayed episode after the last played one.
    pub async fn next_up(user: &User, series: Option<Uuid>) -> laravel::Result<Vec<Item>> {
        let played: HashMap<Uuid, Option<Timestamp>> = UserItem::query()
            .filter(UserItem::user_id.eq(user.id) & UserItem::played.eq(true))
            .get()
            .await?
            .into_iter()
            .map(|d| (d.item_id, d.last_played_at))
            .collect();
        let ids: Vec<Uuid> = played.keys().copied().collect();
        // Ids and series only: full rows of every episode of every watched show are heavy.
        let watched: Vec<(Uuid, Option<Uuid>)> =
            db::table("items").select(["id", "series_id"]).filter(col("id").is_in(&ids)).filter(col("kind").eq("Episode")).get().await?;

        let mut recent: HashMap<Uuid, Timestamp> = HashMap::new();
        for (episode, series) in &watched {
            if let (Some(series), Some(at)) = (series, played[episode]) {
                recent.entry(*series).and_modify(|t| *t = (*t).max(at)).or_insert(at);
            }
        }
        let mut shows: Vec<(Uuid, Timestamp)> = recent.into_iter().filter(|(s, _)| series.is_none_or(|id| id == *s)).collect();
        shows.sort_by(|a, b| b.1.cmp(&a.1));

        let series_ids: Vec<Uuid> = shows.iter().map(|(id, _)| *id).collect();
        let mut by_series: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
        let episodes: Vec<(Uuid, Option<Uuid>)> = db::table("items")
            .select(["id", "series_id"])
            .filter(col("series_id").is_in(&series_ids))
            .filter(col("kind").eq("Episode"))
            .filter(col("parent_index_number").gt(0))
            .order_by("parent_index_number")
            .order_by("index_number")
            .get()
            .await?;
        for (episode, series) in episodes {
            by_series.entry(series.unwrap_or_default()).or_default().push(episode);
        }
        let next: Vec<Uuid> = shows
            .iter()
            .filter_map(|(series, _)| {
                let episodes = by_series.remove(series)?;
                let last = episodes.iter().rposition(|e| played.contains_key(e))?;
                episodes.into_iter().skip(last + 1).find(|e| !played.contains_key(e))
            })
            .collect();
        let mut loaded: HashMap<Uuid, Item> = Item::query().filter(Item::id.is_in(&next)).get().await?.into_iter().map(|i| (i.id, i)).collect();
        Ok(next.iter().filter_map(|id| loaded.remove(id)).collect())
    }

    /// The file on this server, for tools such as ffmpeg that need a path.
    pub fn local_path(&self) -> laravel::Result<PathBuf> {
        media_file(self.path.as_deref().or_abort(404)?)
    }

    /// The codec of the first `kind` stream ("Video", "Audio"), or "" when there is none.
    pub fn codec(&self, kind: &str) -> &str {
        let streams = self.media.as_ref().and_then(|m| m["streams"].as_array());
        streams.and_then(|s| s.iter().find(|s| s["type"] == kind)).and_then(|s| s["codec"].as_str()).unwrap_or("")
    }

    /// Whether a browser plays the file as stored: MP4 or WebM with codecs every browser decodes.
    pub fn browser_playable(&self) -> bool {
        let codec = |kind| self.codec(kind);
        match self.media.as_ref().and_then(|m| m["container"].as_str()) {
            Some("mp4" | "m4v") => codec("Video") == "h264" && matches!(codec("Audio"), "aac" | "mp3" | ""),
            Some("webm") => matches!(codec("Video"), "vp8" | "vp9" | "av1") && matches!(codec("Audio"), "opus" | "vorbis" | ""),
            _ => false,
        }
    }

    /// The file as stored, with byte ranges for seeking.
    pub fn stream(&self) -> laravel::Result<Response> {
        let path = self.path.as_deref().or_abort(404)?;
        let content_type = match self.media.as_ref().and_then(|m| m["container"].as_str()) {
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
