//! Writes our reading state back into a Jellyfin database, so a server can go back to Jellyfin.
//! Ids are Jellyfin's own since the import; users and items Jellyfin does not know are skipped.

use std::collections::HashMap;

use laravel::console::{Console, command};
use laravel::db::{self, col, values};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use super::resources::{data_key, key_parent};
use crate::models::name_id::channel_id;
use crate::models::{Channel, ChannelRating, Item, TunerHost, UserItem};

mod accounts;
mod locks;
mod metadata;
mod prefs;
mod server;

const TICKS: i64 = 10_000_000;

#[derive(Debug, Default)]
pub struct Counts {
    pub updated: u64,
    pub inserted: u64,
    pub skipped: u64,
    pub users: u64,
    pub api_keys: u64,
    pub display_preferences: u64,
    pub locks: u64,
    pub metadata: u64,
}

/// Jellyfin's ids by our `Uuid`, kept as the text it stored (upper-case hyphenated in 10.11).
async fn ids(table: &str) -> laravel::Result<HashMap<Uuid, String>> {
    let ids: Vec<String> = db::table(table).connection("jellyfin").pluck("Id").await?;
    Ok(ids.into_iter().filter_map(|text| Some((Uuid::parse_str(&text).ok()?, text))).collect())
}

fn date(at: Timestamp) -> String {
    at.strftime("%Y-%m-%d %H:%M:%S%.7f").to_string()
}

pub async fn run() -> laravel::Result<Counts> {
    // All or nothing: an export failing halfway would leave Jellyfin's database half rewritten.
    db::connection("jellyfin")?.transaction(async |_| write().await).await
}

async fn write() -> laravel::Result<Counts> {
    let mut counts = Counts { users: accounts::users().await?, api_keys: accounts::api_keys().await?, display_preferences: prefs::display_preferences().await?, ..Counts::default() };
    let jellyfin = |table: &str| db::table(table).connection("jellyfin");
    let (users, items) = (ids("Users").await?, ids("BaseItems").await?);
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
    counts.locks = locks::write(&items).await?;
    counts.metadata = metadata::write(&items).await?;
    Ok(counts)
}

/// Going back to Jellyfin: run it with Jellyfin stopped, then with `--server` once it runs, then stopped again for the reading state.
#[command("jellyfin:export")]
async fn export(
    #[arg(long, help = "Jellyfin's URL: takes back the settings, libraries, collections and playlists through its API, and scans.")]
    server: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    if let Some(server) = server {
        server::run(&server).await?;
        console.line("Done: stop Jellyfin and run jellyfin:export again for the reading state.");
        return Ok(0);
    }
    let counts = run().await?;
    server::grant().await?;
    console.line(format!("{counts:?}"));
    Ok(0)
}
