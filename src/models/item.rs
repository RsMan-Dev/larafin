use std::collections::HashMap;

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
        let watched = Item::query().filter(Item::id.is_in(&ids) & Item::kind.eq("Episode")).get().await?;

        let mut recent: HashMap<Uuid, Timestamp> = HashMap::new();
        for episode in &watched {
            if let (Some(series), Some(at)) = (episode.series_id, played[&episode.id]) {
                recent.entry(series).and_modify(|t| *t = (*t).max(at)).or_insert(at);
            }
        }
        let mut shows: Vec<(Uuid, Timestamp)> = recent.into_iter().filter(|(s, _)| series.is_none_or(|id| id == *s)).collect();
        shows.sort_by(|a, b| b.1.cmp(&a.1));

        let series_ids: Vec<Uuid> = shows.iter().map(|(id, _)| *id).collect();
        let mut by_series: HashMap<Uuid, Vec<Item>> = HashMap::new();
        for episode in Item::query()
            .filter(Item::series_id.is_in(&series_ids) & Item::kind.eq("Episode") & Item::parent_index_number.gt(0))
            .order_by(Item::parent_index_number)
            .order_by(Item::index_number)
            .get()
            .await?
        {
            by_series.entry(episode.series_id.unwrap_or_default()).or_default().push(episode);
        }
        let next: Vec<Item> = shows
            .iter()
            .filter_map(|(series, _)| {
                let episodes = by_series.remove(series)?;
                let last = episodes.iter().rposition(|e| played.contains_key(&e.id))?;
                episodes.into_iter().skip(last + 1).find(|e| !played.contains_key(&e.id))
            })
            .collect();
        Ok(next)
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
