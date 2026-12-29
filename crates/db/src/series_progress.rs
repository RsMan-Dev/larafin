use std::collections::{HashMap, HashSet};

use laravel::db::{self, col};
use laravel::model::{create, model, update};
use laravel::str::Uuid;
use laravel::time::Timestamp;

/// Where a user is in a show, as streaming services keep it: the latest episode watched, at its position, or once
/// finished the first unplayed episode after it. A show the user finished has no row.
#[model(table = "series_progress")]
pub struct SeriesProgress {
    pub id: i64,
    pub user_id: Uuid,
    pub series_id: Uuid,
    pub episode_id: Uuid,
    #[default]
    pub position_ms: i64,
    /// The latest episode was finished: `episode_id` is the next one, for Next Up.
    #[default]
    pub up_next: bool,
    pub last_played_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// An episode of a show, specials and alternate versions left out.
pub struct Episode {
    pub id: Uuid,
    pub series_id: Uuid,
    pub season: Option<i32>,
    pub number: Option<i32>,
    pub sort_name: String,
}

/// A user's state on an episode, a play of an alternate version already counted on its primary.
#[derive(Clone, Copy, Default)]
pub struct Play {
    pub played: bool,
    pub position: i64,
    pub at: Option<Timestamp>,
}

/// A row to store: user, series, episode, position, up next, last played.
pub type Cursor = (Uuid, Uuid, Uuid, i64, bool, Timestamp);

/// The cursors of every (user, show) pair in `plays`, from the shows' `episodes`.
pub fn cursors(mut episodes: Vec<Episode>, plays: &HashMap<(Uuid, Uuid), Play>) -> Vec<Cursor> {
    episodes.sort_by(|a, b| (a.series_id, a.season, a.number, &a.sort_name).cmp(&(b.series_id, b.season, b.number, &b.sort_name)));
    let mut shows: HashMap<Uuid, Vec<&Episode>> = HashMap::new();
    for episode in &episodes {
        shows.entry(episode.series_id).or_default().push(episode);
    }
    let mut users = HashSet::new();
    let by_id: HashMap<Uuid, &Episode> = episodes.iter().map(|e| (e.id, e)).collect();
    for (user, episode) in plays.keys() {
        if let Some(e) = by_id.get(episode) {
            users.insert((*user, e.series_id));
        }
    }
    users.into_iter().filter_map(|(user, series)| {
        let show = &shows[&series];
        let play = |e: &Episode| plays.get(&(user, e.id)).copied().unwrap_or_default();
        let (last, at) = show.iter().enumerate().filter_map(|(i, e)| play(e).at.map(|at| (i, at))).max_by_key(|(_, at)| *at)?;
        let latest = play(show[last]);
        if !latest.played {
            return Some((user, series, show[last].id, latest.position, false, at));
        }
        // Without numbers the latest episode gives no place in the show: the first unplayed one is next.
        let from = if show[last].season.is_some() && show[last].number.is_some() { last + 1 } else { 0 };
        let next = show[from..].iter().find(|e| !play(e).played)?;
        Some((user, series, next.id, play(next).position, true, at))
    })
    .collect()
}

/// Jellyfin's `enableRewatching`: in each show, the next already played episode after the latest one played,
/// unless it was begun again.
pub(crate) fn rewatch(mut episodes: Vec<Episode>, plays: &HashMap<(Uuid, Uuid), Play>, user: Uuid) -> Vec<Cursor> {
    episodes.sort_by(|a, b| (a.series_id, a.season, a.number, &a.sort_name).cmp(&(b.series_id, b.season, b.number, &b.sort_name)));
    let mut shows: HashMap<Uuid, Vec<&Episode>> = HashMap::new();
    for episode in &episodes {
        shows.entry(episode.series_id).or_default().push(episode);
    }
    let play = |e: &Episode| plays.get(&(user, e.id)).copied().unwrap_or_default();
    shows.into_iter().filter_map(|(series, show)| {
        let (last, at) = show.iter().enumerate().filter(|(_, e)| play(e).played).filter_map(|(i, e)| play(e).at.map(|at| (i, at))).max_by_key(|(_, at)| *at)?;
        let from = if show[last].season.is_some() && show[last].number.is_some() { last + 1 } else { 0 };
        let next = show[from..].iter().find(|e| play(e).played)?;
        (play(next).position == 0).then_some((user, series, next.id, 0, true, at))
    })
    .collect()
}

impl SeriesProgress {
    /// Moves the user's cursor in `series` after a change to one of its episodes.
    pub async fn sync(user: Uuid, series: Uuid) -> laravel::Result<()> {
        let episodes = episodes(Some(series), None).await?;
        let plays = plays(Some(user), Some(series)).await?;
        let cursor = cursors(episodes, &plays).into_iter().next();
        let row = SeriesProgress::first_where(SeriesProgress::user_id.eq(user) & SeriesProgress::series_id.eq(series)).await?;
        match (row, cursor) {
            (Some(mut row), Some((_, _, episode, position, up_next, at))) => {
                update!(row { episode_id: episode, position_ms: position, up_next: up_next, last_played_at: at }).await?;
            }
            (None, Some((user, series, episode, position, up_next, at))) => {
                create!(SeriesProgress { user_id: user, series_id: series, episode_id: episode, position_ms: position, up_next: up_next, last_played_at: at }).await?;
            }
            (Some(row), None) => row.delete().await?,
            (None, None) => {}
        }
        Ok(())
    }

    /// The user's rewatching entries of one show or of all (see `rewatch`).
    pub async fn rewatching(user: Uuid, series: Option<Uuid>) -> laravel::Result<Vec<Cursor>> {
        let (episodes, plays) = tokio::try_join!(episodes(series, Some(user)), plays(Some(user), series))?;
        Ok(rewatch(episodes, &plays, user))
    }

    /// Rebuilds every cursor, after a scan or an import changed the shows.
    pub async fn rebuild() -> laravel::Result<()> {
        let rows = cursors(episodes(None, None).await?, &plays(None, None).await?);
        db::table("series_progress").delete().await?;
        for (user, series, episode, position, up_next, at) in rows {
            create!(SeriesProgress { user_id: user, series_id: series, episode_id: episode, position_ms: position, up_next: up_next, last_played_at: at }).await?;
        }
        Ok(())
    }
}

type EpisodeRow = (Uuid, Uuid, Option<i32>, Option<i32>, String);
type PlayRow = (Uuid, Uuid, Option<Uuid>, bool, i64, Option<Timestamp>);

/// The episodes of one show or of all, specials and alternate versions left out; of the shows `played_by` played in.
async fn episodes(series: Option<Uuid>, played_by: Option<Uuid>) -> laravel::Result<Vec<Episode>> {
    let rows: Vec<EpisodeRow> = db::table("items")
        .select(["id", "series_id", "parent_index_number", "index_number", "sort_name"])
        .filter(col("kind").eq("Episode") & col("primary_version_id").is_null() & !col("series_id").is_null())
        .filter(col("parent_index_number").is_null() | col("parent_index_number").ne(0))
        .when_some(series, |q, id| q.filter(col("series_id").eq(id)))
        // A show the user has played nothing of has no rewatching entry: its episodes are not read.
        .when_some(played_by, |q, user| {
            let played = db::table("user_item").join("items", col("items.id").eq(col("user_item.item_id"))).select(["items.series_id"])
                .filter(col("user_item.user_id").eq(user))
                .filter(col("items.kind").eq("Episode"));
            q.filter(col("series_id").is_in(played))
        })
        .get()
        .await?;
    Ok(rows.into_iter().map(|(id, series_id, season, number, sort_name)| Episode { id, series_id, season, number, sort_name }).collect())
}

/// The users' states on episodes, keyed by (user, primary episode).
async fn plays(user: Option<Uuid>, series: Option<Uuid>) -> laravel::Result<HashMap<(Uuid, Uuid), Play>> {
    let rows: Vec<PlayRow> = db::table("user_item")
        .join("items", col("items.id").eq(col("user_item.item_id")))
        .select(["user_item.user_id", "user_item.item_id", "items.primary_version_id", "user_item.played", "user_item.position_ms", "user_item.last_played_at"])
        .filter(col("items.kind").eq("Episode"))
        .when_some(user, |q, id| q.filter(col("user_item.user_id").eq(id)))
        .when_some(series, |q, id| q.filter(col("items.series_id").eq(id)))
        .get()
        .await?;
    let mut plays: HashMap<(Uuid, Uuid), Play> = HashMap::new();
    for (user, item, primary, played, position, at) in rows {
        let play = plays.entry((user, primary.unwrap_or(item))).or_default();
        // The latest report of any version holds the position.
        if at > play.at {
            (play.position, play.at) = (position, at);
        }
        play.played |= played;
    }
    Ok(plays)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(series: Uuid, n: i32) -> Vec<Episode> {
        (1..=n).map(|i| Episode { id: Uuid::from_u128(i as u128), series_id: series, season: Some(1), number: Some(i), sort_name: String::new() }).collect()
    }

    #[test]
    fn the_cursor_follows_the_latest_episode_only() {
        let (user, series) = (Uuid::from_u128(100), Uuid::from_u128(200));
        let at = |s: i64| Some(Timestamp::from_second(s).unwrap());
        let ep = |i: u128| (user, Uuid::from_u128(i));
        // Episodes 2 and 3 left unfinished long ago, 5 finished last: next is 6, not 2.
        let mut plays = HashMap::from([
            (ep(2), Play { played: false, position: 300, at: at(10) }),
            (ep(3), Play { played: false, position: 60, at: at(20) }),
            (ep(5), Play { played: true, position: 0, at: at(30) }),
        ]);
        assert_eq!(cursors(show(series, 8), &plays)[0].2, Uuid::from_u128(6));
        assert!(cursors(show(series, 8), &plays)[0].4);
        // Rewatching episode 3 puts the cursor back there, at its position.
        plays.insert(ep(3), Play { played: false, position: 90, at: at(40) });
        let c = cursors(show(series, 8), &plays)[0];
        assert_eq!((c.2, c.3, c.4), (Uuid::from_u128(3), 90, false));
        // Played episodes after the latest one are skipped; a show finished has no cursor.
        plays.insert(ep(6), Play { played: true, position: 0, at: at(5) });
        plays.insert(ep(5), Play { played: true, position: 0, at: at(50) });
        assert_eq!(cursors(show(series, 8), &plays)[0].2, Uuid::from_u128(7));
        plays.insert(ep(8), Play { played: true, position: 0, at: at(60) });
        assert!(cursors(show(series, 8), &plays).is_empty());
    }
}
