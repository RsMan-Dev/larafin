use std::collections::HashMap;

use laravel::db::AnyTransaction;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::{Episode, Play, cursors};

const SQLITE: &str = "INSERT INTO series_progress (user_id, series_id, episode_id, position_seconds, up_next, last_played_at, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)";
const POSTGRES: &str = "INSERT INTO series_progress (user_id, series_id, episode_id, position_seconds, up_next, last_played_at, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8)";

/// One cursor per user and show, filled from the plays already stored; `SeriesProgress::rebuild` keeps it up to date.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("series_progress", |table| {
            table.id();
            table.foreign_uuid("user_id").references("users").cascade_on_delete();
            table.uuid("series_id");
            table.uuid("episode_id");
            table.integer("position_seconds").default(0);
            table.boolean("up_next").default(false);
            table.timestamp("last_played_at");
            table.timestamps();

            table.unique(["user_id", "series_id"]);
            table.index(["user_id", "last_played_at"]);
        })
        .await?;
    let insert = if tx.driver() == laravel::db::Driver::Postgres { POSTGRES } else { SQLITE };
    let mut episodes = Vec::new();
    let rows = tx.query("SELECT id, series_id, parent_index_number, index_number, sort_name FROM items WHERE kind = 'Episode' AND primary_version_id IS NULL AND series_id IS NOT NULL AND (parent_index_number IS NULL OR parent_index_number <> 0)").select().await?;
    for row in rows {
        episodes.push(Episode { id: row.try_get("id")?, series_id: row.try_get("series_id")?, season: row.try_get("parent_index_number")?, number: row.try_get("index_number")?, sort_name: row.try_get("sort_name")? });
    }
    let mut plays: HashMap<(Uuid, Uuid), Play> = HashMap::new();
    let rows = tx.query("SELECT user_item.user_id, user_item.item_id, items.primary_version_id, user_item.played, user_item.position_seconds, user_item.last_played_at FROM user_item JOIN items ON items.id = user_item.item_id WHERE items.kind = 'Episode'").select().await?;
    for row in rows {
        let item: Uuid = row.try_get("item_id")?;
        let primary: Option<Uuid> = row.try_get("primary_version_id")?;
        let play = plays.entry((row.try_get("user_id")?, primary.unwrap_or(item))).or_default();
        let (position, at): (i32, Option<Timestamp>) = (row.try_get("position_seconds")?, row.try_get("last_played_at")?);
        // The latest report of any version holds the position.
        if at > play.at {
            (play.position, play.at) = (i64::from(position), at);
        }
        play.played |= row.try_get::<bool>("played")?;
    }
    for (user, series, episode, position, up_next, at) in cursors(episodes, &plays) {
        tx.query(insert).bind(user).bind(series).bind(episode).bind(position as i32).bind(up_next).bind(at).bind(at).bind(at).statement().await?;
    }
    Ok(())
}
