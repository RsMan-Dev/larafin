//! Our reading state and our likes on channels, written into Jellyfin's `UserData`: a row per user and item.

use std::collections::HashMap;

use laravel::db::{self, col, values};
use laravel::str::Uuid;

use crate::convert::date;
use crate::export::Counts;
use larafin_db::name_id::channel_id;
use larafin_db::{Channel, ChannelRating, Item, TunerHost, UserItem};
use larafin_item_resources::{data_key, key_parent};

const TICKS: i64 = 10_000_000;

/// Writes the reading state of each `UserItem` and the likes on channels; a user or item Jellyfin does not know is skipped.
pub(crate) async fn write(users: &HashMap<Uuid, String>, items: &HashMap<Uuid, String>, counts: &mut Counts) -> laravel::Result<()> {
    let jellyfin = |table: &str| db::table(table).connection("jellyfin");
    for row in UserItem::query().get().await? {
        let (Some(user), Some(item)) = (users.get(&row.user_id), items.get(&row.item_id)) else {
            counts.skipped += 1;
            continue;
        };
        let state = || values! {
            Played: row.played,
            PlayCount: row.play_count,
            PlaybackPositionTicks: row.position_ms * (TICKS / 1000),
            IsFavorite: row.is_favorite,
            LastPlayedDate: row.last_played_at.map(date),
            AudioStreamIndex: row.audio_stream_index,
            SubtitleStreamIndex: row.subtitle_stream_index,
            Rating: row.rating,
            Likes: row.rating.map(|r| r >= 6.5),
        };
        // Jellyfin may hold several keys per item (provider ids); every one gets our state.
        let rows = jellyfin("UserData").filter(col("ItemId").eq(item) & col("UserId").eq(user));
        if rows.update(state()).await? > 0 {
            counts.updated += 1;
        } else {
            let key = match (row.data_key.clone(), Item::find(row.item_id).await?) {
                (Some(key), _) => key,
                (None, Some(found)) => data_key(&found, key_parent(&found).await?.as_ref()),
                (None, None) => row.item_id.hyphenated().to_string(),
            };
            let new = state().set("ItemId", item.as_str()).set("UserId", user.as_str()).set("CustomDataKey", key);
            jellyfin("UserData").insert(new).await?;
            counts.inserted += 1;
        }
    }
    for row in ChannelRating::query().get().await? {
        let channel = match Uuid::parse_str(&row.channel_id) {
            Ok(id) => Channel::find(id).await?,
            Err(_) => None,
        };
        let host = match &channel {
            Some(c) => TunerHost::find(c.tuner_host_id).await?,
            None => None,
        };
        let (Some(user), Some(id)) = (users.get(&row.user_id), host.zip(channel).and_then(|(h, c)| channel_id(&h.kind, &h.url, &c.stream_url, c.number.as_deref()))) else {
            counts.skipped += 1;
            continue;
        };
        let item = id.hyphenated().to_string().to_uppercase();
        let rows = jellyfin("UserData").filter(col("ItemId").eq(item.as_str()) & col("UserId").eq(user.as_str()));
        if rows.update(values! { Likes: row.likes }).await? == 0 {
            let key = id.hyphenated().to_string();
            let new = values! { ItemId: item.as_str(), UserId: user.as_str(), CustomDataKey: key, Likes: row.likes, IsFavorite: false, PlayCount: 0_i32, PlaybackPositionTicks: 0_i64, Played: false };
            jellyfin("UserData").insert(new).await?;
        }
    }
    Ok(())
}
