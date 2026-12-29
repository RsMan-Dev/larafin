//! Reading state and favorites by user.

use std::collections::{HashMap, HashSet};

use laravel::db::{self, Values, values};
use laravel::str::Uuid;

use crate::convert::{instant, now};
use crate::tables::read;
use larafin_db::name_id::channel_id;
use larafin_db::{Channel, TunerHost};
use larafin_item_resources::studio_id;
use larafin_names::name_key;

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct UserDataRow {
    ItemId: Uuid,
    UserId: Uuid,
    CustomDataKey: String,
    AudioStreamIndex: Option<i32>,
    IsFavorite: bool,
    LastPlayedDate: Option<String>,
    PlayCount: i32,
    PlaybackPositionTicks: i64,
    Played: bool,
    SubtitleStreamIndex: Option<i32>,
    Likes: Option<bool>,
    Rating: Option<f64>,
}

/// Favorites on persons, studios and genres, one per user and name. Jellyfin keys them by item, we by name id: a person
/// is matched by its lowercased ASCII name as in `people()`, a genre by name; the ones with no match are left out.
pub(crate) async fn name_favorites(named: &HashMap<Uuid, (&'static str, String)>, persons: &HashMap<String, Uuid>, genres: &HashMap<String, Uuid>, users: &HashSet<Uuid>) -> laravel::Result<Vec<Values>> {
    let persons: HashMap<String, Uuid> = persons.iter().map(|(name, id)| (name.to_ascii_lowercase(), *id)).collect();
    let mut rows: HashMap<(Uuid, String), Values> = HashMap::new();
    let now = now();
    for d in read::<UserDataRow>("UserData").await? {
        let Some((kind, name)) = named.get(&d.ItemId).filter(|_| d.IsFavorite && users.contains(&d.UserId)) else { continue };
        let name_id = match *kind {
            "Studio" => Some(studio_id(name)),
            "Person" => persons.get(&name.to_ascii_lowercase()).map(|id| id.simple().to_string()),
            _ => genres.get(name).map(|id| id.simple().to_string()),
        };
        let Some(name_id) = name_id else { continue };
        let data_key = if d.CustomDataKey.is_empty() { name_key(kind, name) } else { d.CustomDataKey.clone() };
        rows.entry((d.UserId, name_id.clone())).or_insert_with(|| values! { user_id: d.UserId, name_id: name_id, data_key: data_key, created_at: now, updated_at: now });
    }
    Ok(rows.into_values().collect())
}

/// One reading state per (user, item). Jellyfin reads the row under the item's first key that has one, provider
/// keys (TMDb, TVDB, IMDb, with an episode's suffix) before the item id, so those win, then the most recently played.
pub(crate) async fn user_items(ids: &HashSet<Uuid>, users: &HashSet<Uuid>) -> laravel::Result<Vec<Values>> {
    let mut latest: HashMap<(Uuid, Uuid), UserDataRow> = HashMap::new();
    for d in read::<UserDataRow>("UserData").await? {
        if !ids.contains(&d.ItemId) || !users.contains(&d.UserId) {
            continue;
        }
        let key = (d.UserId, d.ItemId);
        let rank = |k: &str| if k.is_empty() || Uuid::parse_str(k).is_ok() { 2 } else if k.bytes().all(|b| b.is_ascii_digit()) { 0 } else { 1 };
        if latest.get(&key).is_none_or(|old| (rank(&d.CustomDataKey), std::cmp::Reverse(&d.LastPlayedDate)) < (rank(&old.CustomDataKey), std::cmp::Reverse(&old.LastPlayedDate))) {
            latest.insert(key, d);
        }
    }
    let now = now();
    Ok(latest
        .into_values()
        .map(|d| {
            let rating = d.Rating.or(d.Likes.map(|likes| if likes { 10.0 } else { 1.0 }));
            values! {
                user_id: d.UserId,
                item_id: d.ItemId,
                rating: rating,
                likes: rating.map(|r| r >= 6.5),
                played: d.Played,
                play_count: d.PlayCount,
                position_ms: d.PlaybackPositionTicks / 10_000,
                is_favorite: d.IsFavorite,
                last_played_at: d.LastPlayedDate.as_deref().and_then(instant),
                audio_stream_index: d.AudioStreamIndex,
                subtitle_stream_index: d.SubtitleStreamIndex,
                data_key: Some(d.CustomDataKey).filter(|k| !k.is_empty()),
                created_at: now,
                updated_at: now,
            }
        })
        .collect())
}

/// Likes on channels, one per user and channel: Jellyfin keys them by the channel item, we by the channel's id, found by its tuner.
pub(crate) async fn channel_ratings(users: &HashSet<Uuid>) -> laravel::Result<Vec<Values>> {
    let hosts: HashMap<Uuid, TunerHost> = TunerHost::query().get().await?.into_iter().map(|h| (h.id, h)).collect();
    let channels: HashMap<Uuid, Uuid> = Channel::query().get().await?.into_iter().filter_map(|c| { let h = hosts.get(&c.tuner_host_id)?; Some((channel_id(&h.kind, &h.url, &c.stream_url, c.number.as_deref())?, c.id)) }).collect();
    let mut rows: HashMap<(Uuid, Uuid), Values> = HashMap::new();
    let now = now();
    for d in read::<UserDataRow>("UserData").await? {
        let (Some(likes), Some(channel)) = (d.Likes, channels.get(&d.ItemId)) else { continue };
        if users.contains(&d.UserId) {
            rows.insert((d.UserId, *channel), values! { user_id: d.UserId, channel_id: channel.simple().to_string(), likes: likes, created_at: now, updated_at: now });
        }
    }
    Ok(rows.into_values().collect())
}
