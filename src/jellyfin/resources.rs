//! Jellyfin's shapes for our models, in snake_case: `Pascal` writes the keys.

use std::collections::HashMap;

use laravel::str::Uuid;
use serde::{Serialize, Serializer};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::jellyfin::pascal::Verbatim;
use crate::models::{Item, ItemPerson, Person, User, UserItem};

pub const TICKS: i64 = 10_000_000;

/// Jellyfin sends ids with or without dashes, in any case.
pub fn parse_id(id: &str) -> Option<Uuid> {
    Uuid::parse_str(id).ok()
}

/// Jellyfin writes ids without dashes.
pub fn id<S: Serializer>(id: &Uuid, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(&id.simple())
}

fn opt_id<S: Serializer>(id: &Option<Uuid>, serializer: S) -> Result<S::Ok, S::Error> {
    match id {
        Some(id) => serializer.collect_str(&id.simple()),
        None => serializer.serialize_none(),
    }
}

pub fn ticks(seconds: impl Into<i64>) -> i64 {
    seconds.into() * TICKS
}

/// Changes when the file changes, so clients can cache images by it.
pub fn image_tag(image: &Value) -> String {
    let key = format!("{}{}{}", image["disk"], image["path"], image["modified"]);
    hex::encode(&Sha256::digest(key)[..16])
}

pub fn image<'a>(item: &'a Item, kind: &str, index: usize) -> Option<&'a Value> {
    images(item).iter().filter(|i| i["type"] == kind).nth(index)
}

fn image_in<'a>(images: &'a Option<Value>, kind: &str) -> Option<&'a Value> {
    images.as_ref().and_then(Value::as_array)?.iter().find(|i| i["type"] == kind)
}

fn images(item: &Item) -> &[Value] {
    item.images.as_ref().and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

#[derive(Serialize)]
pub struct ItemResource<'a> {
    #[serde(serialize_with = "id")]
    pub id: Uuid,
    pub server_id: &'a str,
    pub name: &'a str,
    pub sort_name: &'a str,
    pub original_title: Option<&'a str>,
    #[serde(rename = "type")]
    pub kind: &'a str,
    pub is_folder: bool,
    pub overview: Option<&'a str>,
    pub taglines: Vec<&'a str>,
    pub production_year: Option<i32>,
    pub premiere_date: Option<String>,
    pub end_date: Option<String>,
    pub index_number: Option<i32>,
    pub parent_index_number: Option<i32>,
    pub run_time_ticks: Option<i64>,
    pub community_rating: Option<f64>,
    pub critic_rating: Option<f64>,
    pub official_rating: Option<&'a str>,
    pub genres: Vec<&'a str>,
    pub tags: &'a Option<Value>,
    pub studios: Vec<Value>,
    pub provider_ids: Verbatim<&'a Option<Value>>,
    pub date_created: String,
    #[serde(serialize_with = "opt_id")]
    pub parent_id: Option<Uuid>,
    #[serde(serialize_with = "opt_id")]
    pub series_id: Option<Uuid>,
    pub series_name: Option<&'a str>,
    pub series_primary_image_tag: Option<String>,
    #[serde(serialize_with = "opt_id")]
    pub season_id: Option<Uuid>,
    pub season_name: Option<&'a str>,
    #[serde(serialize_with = "opt_id")]
    pub parent_backdrop_item_id: Option<Uuid>,
    pub parent_backdrop_image_tags: Vec<String>,
    #[serde(serialize_with = "opt_id")]
    pub parent_logo_item_id: Option<Uuid>,
    pub parent_logo_image_tag: Option<String>,
    pub container: Option<&'a str>,
    pub has_subtitles: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub video_type: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub child_count: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<Value>,
    pub image_tags: Map<String, Value>,
    pub backdrop_image_tags: Vec<String>,
    pub image_blur_hashes: Verbatim<Map<String, Value>>,
    pub primary_image_aspect_ratio: Option<f64>,
    pub location_type: &'static str,
    pub media_type: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_data: Option<UserDataResource>,
}

impl<'a> ItemResource<'a> {
    /// `related` holds the series and seasons of the items being listed.
    pub fn new(item: &'a Item, user_data: Option<&UserItem>, related: &'a HashMap<Uuid, Item>, child_count: Option<u64>, server_id: &'a str) -> Self {
        let series = item.series_id.and_then(|id| related.get(&id));
        let season = item.parent_id.filter(|_| item.kind == "Episode").and_then(|id| related.get(&id));
        let streams = item.media.as_ref().and_then(|m| m["streams"].as_array());
        let parent_backdrops: Vec<String> = series.map(|s| images(s).iter().filter(|i| i["type"] == "Backdrop").map(image_tag).collect()).unwrap_or_default();
        let parent_logo = series.and_then(|s| image(s, "Logo", 0)).map(image_tag);
        let (mut image_tags, mut blur_hashes, mut backdrop_image_tags) = (Map::new(), Map::new(), Vec::new());
        for image in images(item) {
            let (kind, tag) = (image["type"].as_str().unwrap_or_default(), image_tag(image));
            if let Some(hash) = image["blurhash"].as_str() {
                blur_hashes.entry(kind).or_insert_with(|| json!({}))[&tag] = hash.into();
            }
            if kind == "Backdrop" {
                backdrop_image_tags.push(tag);
            } else {
                image_tags.entry(kind).or_insert(tag.into());
            }
        }
        let playable = matches!(item.kind.as_str(), "Movie" | "Episode");
        Self {
            id: item.id,
            server_id,
            name: &item.name,
            sort_name: &item.sort_name,
            original_title: item.original_title.as_deref(),
            kind: &item.kind,
            is_folder: !playable,
            overview: item.overview.as_deref(),
            taglines: item.tagline.as_deref().into_iter().collect(),
            production_year: item.year,
            premiere_date: item.premiere_date.map(|d| format!("{d}T00:00:00.0000000Z")),
            end_date: item.end_date.map(|d| format!("{d}T00:00:00.0000000Z")),
            index_number: item.index_number,
            parent_index_number: item.parent_index_number,
            run_time_ticks: item.runtime_seconds.map(ticks),
            community_rating: item.community_rating,
            critic_rating: item.critic_rating,
            official_rating: item.official_rating.as_deref(),
            genres: item.genres.try_loaded().into_iter().flatten().map(|g| g.name.as_str()).collect(),
            tags: &item.tags,
            studios: names(&item.studios),
            provider_ids: Verbatim(&item.provider_ids),
            date_created: item.created_at.to_string(),
            parent_id: item.parent_id.or(item.library_id),
            series_id: item.series_id,
            series_name: series.map(|s| s.name.as_str()),
            series_primary_image_tag: series.and_then(|s| image(s, "Primary", 0)).map(image_tag),
            season_id: season.map(|s| s.id),
            season_name: season.map(|s| s.name.as_str()),
            parent_backdrop_item_id: series.filter(|_| !parent_backdrops.is_empty()).map(|s| s.id),
            parent_backdrop_image_tags: parent_backdrops,
            parent_logo_item_id: series.filter(|_| parent_logo.is_some()).map(|s| s.id),
            parent_logo_image_tag: parent_logo,
            container: item.media.as_ref().and_then(|m| m["container"].as_str()),
            has_subtitles: streams.is_some_and(|s| s.iter().any(|s| s["type"] == "Subtitle")),
            video_type: playable.then_some("VideoFile"),
            child_count,
            people: people(item),
            image_tags,
            backdrop_image_tags,
            image_blur_hashes: Verbatim(blur_hashes),
            primary_image_aspect_ratio: image(item, "Primary", 0).and_then(|p| Some(p["width"].as_f64()? / p["height"].as_f64()?)),
            location_type: "FileSystem",
            media_type: if playable { "Video" } else { "Unknown" },
            user_data: user_data.map(|u| UserDataResource::new(u, item)),
        }
    }
}

fn people(item: &Item) -> Vec<Value> {
    let mut people: Vec<_> = item.people.try_loaded().into_iter().flatten().collect();
    let rank = |kind: &str| ["Actor", "GuestStar", "Director", "Writer", "Producer"].iter().position(|k| *k == kind).unwrap_or(5);
    people.sort_by_key(|p| (rank(&p.join.kind), p.join.position));
    people.into_iter().map(person).collect()
}

fn person(p: &laravel::model::Joined<Person, ItemPerson>) -> Value {
    json!({ "name": p.name, "id": p.id.simple().to_string(), "role": p.join.role, "type": p.join.kind,
        "primary_image_tag": image_in(&p.images, "Primary").map(image_tag) })
}

fn names(list: &Option<Value>) -> Vec<Value> {
    list.as_ref().and_then(Value::as_array).into_iter().flatten().map(|name| json!({ "name": name })).collect()
}

#[derive(Serialize)]
pub struct UserDataResource {
    pub playback_position_ticks: i64,
    pub played_percentage: Option<f64>,
    pub play_count: i32,
    pub is_favorite: bool,
    pub played: bool,
    pub last_played_date: Option<String>,
    pub key: String,
    #[serde(serialize_with = "id")]
    pub item_id: Uuid,
}

impl UserDataResource {
    pub fn new(data: &UserItem, item: &Item) -> Self {
        let runtime = item.runtime_seconds.filter(|r| *r > 0);
        Self {
            playback_position_ticks: ticks(data.position_seconds),
            played_percentage: runtime.filter(|_| data.position_seconds > 0).map(|r| 100.0 * f64::from(data.position_seconds) / f64::from(r)),
            play_count: data.play_count,
            is_favorite: data.is_favorite,
            played: data.played,
            last_played_date: data.last_played_at.map(|t| t.to_string()),
            key: item.id.simple().to_string(),
            item_id: item.id,
        }
    }
}

/// Streams are stored in snake_case at import; we only direct-play the file.
pub fn media_source(item: &Item) -> Value {
    let media = item.media.clone().unwrap_or_default();
    json!({
        "protocol": "File", "id": item.id.simple().to_string(), "type": "Default", "container": media["container"], "size": item.size,
        "name": item.name, "is_remote": false, "run_time_ticks": item.runtime_seconds.map(ticks), "supports_direct_play": true,
        "supports_direct_stream": true, "supports_transcoding": true, "media_streams": media["streams"],
        "chapters": media["chapters"].as_array().into_iter().flatten()
            .map(|c| json!({ "name": c["name"], "start_position_ticks": (c["start_seconds"].as_f64().unwrap_or(0.0) * TICKS as f64) as i64 }))
            .collect::<Vec<_>>(),
    })
}

#[derive(Serialize)]
pub struct UserResource<'a> {
    #[serde(serialize_with = "id")]
    pub id: Uuid,
    pub name: &'a str,
    pub server_id: &'a str,
    pub has_password: bool,
    pub has_configured_password: bool,
    pub last_login_date: Option<String>,
    pub last_activity_date: Option<String>,
    pub configuration: Value,
    pub policy: Value,
}

impl<'a> UserResource<'a> {
    pub fn new(user: &'a User, server_id: &'a str) -> Self {
        let mut policy = user.policy.clone().unwrap_or_else(|| json!({ "enable_all_folders": true, "enable_media_playback": true }));
        if let Some(policy) = policy.as_object_mut() {
            policy.retain(|key, _| key != "IsAdministrator" && key != "IsDisabled");
        }
        policy["is_administrator"] = user.is_admin.into();
        policy["is_disabled"] = user.is_disabled.into();
        Self {
            id: user.id,
            name: &user.name,
            server_id,
            has_password: true,
            has_configured_password: true,
            last_login_date: user.last_login_at.map(|t| t.to_string()),
            last_activity_date: user.last_activity_at.map(|t| t.to_string()),
            configuration: user.configuration.clone().unwrap_or_else(|| json!({})),
            policy,
        }
    }
}
