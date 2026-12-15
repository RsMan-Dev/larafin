//! The part of Jellyfin's per-item `Data` JSON that we read.

use laravel::db;
use laravel::str::Uuid;
use serde::Deserialize;

use crate::models::Trailer;

#[allow(non_snake_case)]
#[derive(db::FromRow)]
pub(super) struct DataRow {
    pub(super) Id: Uuid,
    pub(super) Data: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct ItemData {
    pub(super) status: Option<String>,
    remote_trailers: Option<Vec<RemoteTrailer>>,
    airs_before_season_number: Option<i64>,
    airs_after_season_number: Option<i64>,
    airs_before_episode_number: Option<i64>,
    index_number_end: Option<i64>,
    pub(super) open_access: Option<bool>,
    pub(super) owner_user_id: Option<String>,
    pub(super) shares: Option<Vec<Share>>,
    pub(super) linked_children: Option<Vec<LinkedChild>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RemoteTrailer {
    url: Option<String>,
    name: Option<String>,
    language: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Share {
    pub(super) user_id: Option<String>,
    pub(super) can_edit: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct LinkedChild {
    pub(super) item_id: Option<String>,
    pub(super) path: Option<String>,
}

impl ItemData {
    /// An unreadable or absent `Data` is an item with nothing in it.
    pub(super) fn parse(text: Option<&str>) -> Self {
        text.and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default()
    }

    /// A special's `AirsBeforeSeasonNumber`, `AirsAfterSeasonNumber` and `AirsBeforeEpisodeNumber`.
    pub(super) fn airs(&self) -> [Option<i32>; 4] {
        [self.airs_before_season_number, self.airs_after_season_number, self.airs_before_episode_number, self.index_number_end].map(|n| n.map(|n| n as i32))
    }

    /// The `RemoteTrailers`; an entry without `Url` is dropped.
    pub(super) fn trailers(&self) -> Vec<Trailer> {
        let all = self.remote_trailers.iter().flatten();
        all.filter_map(|t| Some(Trailer { url: t.url.clone()?, name: t.name.clone(), language: t.language.clone() })).collect()
    }
}
