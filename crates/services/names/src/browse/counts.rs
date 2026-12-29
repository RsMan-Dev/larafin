//! The item counts of the name lists: per element, by kind, and the episodes a series lends its genres and studios.

use std::collections::HashMap;

use laravel::db::{self, col};
use laravel::str::Uuid;
use serde::Serialize;

use larafin_db::User;
use larafin_item_query::{ItemQuery, conditions};

/// Item counts by element Id, then by kind: genres, studios and persons.
pub type Tally = HashMap<String, HashMap<String, u64>>;

/// Jellyfin's `ItemCounts` of a genre, studio or person; every field is absent unless asked for.
#[derive(Serialize, Default, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct NameCounts {
    #[serde(skip_serializing_if = "Option::is_none")]
    child_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    program_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    series_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    episode_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    movie_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    trailer_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    album_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    song_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    artist_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    music_video_count: Option<u64>,
}

impl NameCounts {
    /// The counts of `id`, or none when the request did not ask (`tally` is `None`).
    pub fn of(tally: Option<&Tally>, id: &str) -> Self {
        let Some(tally) = tally else { return Self::default() };
        let kinds = tally.get(id);
        let n = |kind: &str| Some(kinds.and_then(|k| k.get(kind)).copied().unwrap_or(0));
        let (program, series, episode, movie, trailer, album, song, artist, video) = (n("LiveTvProgram"), n("Series"), n("Episode"), n("Movie"), n("Trailer"), n("MusicAlbum"), n("Audio"), n("MusicArtist"), n("MusicVideo"));
        let child_count = [program, series, episode, movie, trailer, album, song, artist, video].iter().flatten().sum();
        Self { child_count: Some(child_count), program_count: program, series_count: series, episode_count: episode, movie_count: movie, trailer_count: trailer, album_count: album, song_count: song, artist_count: artist, music_video_count: video }
    }
}

/// The request's filters without its kind filter, so the counts cover every kind.
// shortcut: other ItemQuery filters also narrow the counts, Jellyfin keeps only parent, media type, exclusions and played; narrow the clone if a client shows wrong counts.
pub async fn scoped(user: &User, query: &ItemQuery) -> laravel::Result<Vec<db::Condition>> {
    let mut clone = query.clone();
    clone.include_item_types = None;
    conditions(user, &clone).await
}

/// Visible episodes per series of `series` under the request's filters: what a series lends its genres and studios to.
pub async fn episodes_per_series(conds: Vec<db::Condition>, series: &[Uuid]) -> laravel::Result<HashMap<Uuid, u64>> {
    if series.is_empty() {
        return Ok(HashMap::new());
    }
    let rows = conds.into_iter().fold(db::table("items"), |q, c| q.filter(c))
        .filter(col("kind").eq("Episode") & col("series_id").is_in(series))
        .group_by(["series_id"]).select(("series_id", col("*").count().alias("total")))
        .get::<(Uuid, i64)>().await?;
    Ok(rows.into_iter().map(|(s, n)| (s, n as u64)).collect())
}
