//! The part of Jellyfin's per-item `Data` JSON that we read.

use laravel::db;
use laravel::str::Uuid;
use serde::Deserialize;

use larafin_db::Trailer;

#[allow(non_snake_case)]
#[derive(db::FromRow)]
pub(crate) struct DataRow {
    pub(crate) Id: Uuid,
    pub(crate) Data: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct ItemData {
    pub(crate) status: Option<String>,
    remote_trailers: Option<Vec<RemoteTrailer>>,
    airs_before_season_number: Option<i64>,
    airs_after_season_number: Option<i64>,
    airs_before_episode_number: Option<i64>,
    index_number_end: Option<i64>,
    pub(crate) open_access: Option<bool>,
    pub(crate) owner_user_id: Option<String>,
    pub(crate) shares: Option<Vec<Share>>,
    pub(crate) linked_children: Option<Vec<LinkedChild>>,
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
pub(crate) struct Share {
    pub(crate) user_id: Option<String>,
    pub(crate) can_edit: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct LinkedChild {
    pub(crate) item_id: Option<String>,
    pub(crate) path: Option<String>,
}

impl ItemData {
    /// An unreadable or absent `Data` is an item with nothing in it.
    pub(crate) fn parse(text: Option<&str>) -> Self {
        text.and_then(|t| serde_json::from_str(t).ok()).unwrap_or_default()
    }

    /// A special's `AirsBeforeSeasonNumber`, `AirsAfterSeasonNumber` and `AirsBeforeEpisodeNumber`.
    pub(crate) fn airs(&self) -> [Option<i32>; 4] {
        [self.airs_before_season_number, self.airs_after_season_number, self.airs_before_episode_number, self.index_number_end].map(|n| n.map(|n| n as i32))
    }

    /// The `RemoteTrailers`; an entry without `Url` is dropped.
    pub(crate) fn trailers(&self) -> Vec<Trailer> {
        let all = self.remote_trailers.iter().flatten();
        all.filter_map(|t| Some(Trailer { url: t.url.clone()?, name: t.name.clone(), language: t.language.clone() })).collect()
    }
}
