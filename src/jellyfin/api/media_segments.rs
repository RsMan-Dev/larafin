//! Jellyfin's `/MediaSegments`: the intros, credits... the extensions detected.

use laravel::prelude::*;
use larafin_json::Json;

use crate::jellyfin::api::listing::Page;
use crate::jellyfin::resources::parse_id;
use crate::models::{MediaSegment, User};

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SegmentQuery {
    /// Comma-separated kinds; all when absent.
    include_segment_types: Option<String>,
}

pub async fn index(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<SegmentQuery>) -> laravel::Result<Json<Page<MediaSegment>>> {
    let id = parse_id(&id).ok_or_else(|| laravel::abort(404))?;
    crate::jellyfin::api::items::find_visible(id, &user).await?.or_abort(404)?;
    let wanted: Option<Vec<String>> = query.include_segment_types.map(|t| t.split(',').map(|k| k.trim().to_owned()).filter(|k| !k.is_empty()).collect());
    let mut items = MediaSegment::query().filter(MediaSegment::item_id.eq(id)).order_by(MediaSegment::start_ticks.asc()).get().await?;
    // A removed or turned off extension's segments are no longer served.
    items.retain(|s| crate::extensions::get(&s.extension).is_some_and(|e| e.enabled));
    if let Some(wanted) = wanted.filter(|w| !w.is_empty()) {
        items.retain(|s| wanted.iter().any(|k| k.eq_ignore_ascii_case(&s.kind)));
    }
    Ok(Json(Page { total_record_count: items.len() as u64, items, start_index: 0, owner_id: None }))
}
