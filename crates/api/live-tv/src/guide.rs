//! The guide: the refresh queued after a change to a tuner or a listing provider, and the span of days the guide shows.

use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use larafin_db::{AdminPolicy, User};
use larafin_item_resources::ticks_time;
use larafin_jobs::RefreshGuide;
use larafin_json::Json;

/// Jellyfin queues a guide refresh when a tuner or a listing provider is added or removed; a failed refresh does not undo the change.
pub(crate) async fn refresh_guide() {
    if let Err(error) = RefreshGuide.dispatch().await {
        tracing::warn!(?error, "guide refresh failed");
    }
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct GuideInfo {
    #[serde(serialize_with = "ticks_time")]
    #[schemars(with = "String")]
    start_date: Timestamp,
    #[serde(serialize_with = "ticks_time")]
    #[schemars(with = "String")]
    end_date: Timestamp,
}

/// `GET /live_tv/guide_info`: the first start and the last end of the programmes.
pub async fn guide_info(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<GuideInfo>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    // GuideManager.cs:89-98: now and the 7 default guide days, whatever the programmes.
    let now = laravel::now().timestamp();
    let week = Timestamp::from_second(now.as_second() + 7 * 86_400)?;
    Ok(Json(GuideInfo { start_date: now, end_date: week }))
}
