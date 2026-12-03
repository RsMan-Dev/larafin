//! Models serialize themselves (serde attributes); these structs only add fields computed per request.

use laravel::str::Uuid;
use serde::Serialize;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::models::{Item, User, UserItem};

/// Jellyfin sends ids with or without dashes, in any case.
pub fn parse_id(id: &str) -> Option<Uuid> {
    Uuid::parse_str(id).ok()
}

/// Changes when the file changes, so clients can cache images by it.
pub fn image_tag(image: &Value) -> String {
    let key = format!("{}{}{}", image["disk"], image["path"], image["modified"]);
    hex::encode(&Sha256::digest(key)[..16])
}

pub fn image<'a>(item: &'a Item, kind: &str, index: usize) -> Option<&'a Value> {
    images(item).iter().filter(|i| i["type"] == kind).nth(index)
}

fn images(item: &Item) -> &[Value] {
    item.images.as_ref().and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ItemResource<'a> {
    #[serde(flatten)]
    pub item: &'a Item,
    pub server_id: &'a str,
    pub is_folder: bool,
    pub image_tags: Map<String, Value>,
    pub backdrop_image_tags: Vec<String>,
    pub image_blur_hashes: Map<String, Value>,
    pub primary_image_aspect_ratio: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_data: Option<&'a UserItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series_name: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub series_primary_image_tag: Option<String>,
}

impl<'a> ItemResource<'a> {
    pub fn new(item: &'a Item, user_data: Option<&'a UserItem>, series: Option<&'a Item>, server_id: &'a str) -> Self {
        let (mut image_tags, mut image_blur_hashes, mut backdrop_image_tags) = (Map::new(), Map::new(), Vec::new());
        for image in images(item) {
            let (kind, tag) = (image["type"].as_str().unwrap_or_default(), image_tag(image));
            if let Some(hash) = image["blurhash"].as_str() {
                let hashes = image_blur_hashes.entry(kind).or_insert_with(|| json!({}));
                hashes[&tag] = hash.into();
            }
            if kind == "Backdrop" {
                backdrop_image_tags.push(tag);
            } else {
                image_tags.entry(kind).or_insert(tag.into());
            }
        }
        Self {
            item,
            server_id,
            is_folder: !matches!(item.kind.as_str(), "Movie" | "Episode"),
            image_tags,
            backdrop_image_tags,
            image_blur_hashes,
            primary_image_aspect_ratio: image(item, "Primary", 0).and_then(|p| Some(p["width"].as_f64()? / p["height"].as_f64()?)),
            user_data,
            series_name: series.map(|s| s.name.as_str()),
            series_primary_image_tag: series.and_then(|s| image(s, "Primary", 0)).map(image_tag),
        }
    }
}

/// Streams are stored at import in Jellyfin's `MediaStream` shape; we only direct-play the file.
pub fn media_source(item: &Item) -> Value {
    let media = item.media.clone().unwrap_or_default();
    json!({
        "Protocol": "File", "Id": item.id, "Type": "Default", "Container": media["container"], "Size": item.size,
        "Name": item.name, "IsRemote": false, "RunTimeTicks": item.runtime_ticks, "SupportsDirectPlay": true,
        "SupportsDirectStream": true, "SupportsTranscoding": true, "MediaStreams": media["streams"], "Chapters": media["chapters"],
    })
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct UserResource<'a> {
    #[serde(flatten)]
    pub user: &'a User,
    pub server_id: &'a str,
    pub has_password: bool,
    pub policy: Value,
}

impl<'a> UserResource<'a> {
    pub fn new(user: &'a User, server_id: &'a str) -> Self {
        let mut policy = user.policy.clone().unwrap_or_else(|| json!({ "EnableAllFolders": true, "EnableMediaPlayback": true }));
        policy["IsAdministrator"] = user.is_admin.into();
        policy["IsDisabled"] = user.is_disabled.into();
        Self { user, server_id, has_password: true, policy }
    }
}
