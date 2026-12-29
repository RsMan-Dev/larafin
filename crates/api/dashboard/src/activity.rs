//! The activity log: what the server did, filtered and sorted as Jellyfin's dashboard asks.

use laravel::db::col;
use laravel::prelude::*;
use serde::Serialize;

use larafin_db::{Activity, AdminPolicy, User};
use larafin_item_resources::Page;
use larafin_json::Json;

/// The kinds Jellyfin logs above information.
const ALERTS: [&str; 3] = ["AuthenticationFailed", "UserLockedOut", "ScheduledTaskFailed"];

/// Jellyfin logs its alerts as errors, the rest as information.
fn severity(kind: &str) -> &'static str {
    if ALERTS.contains(&kind) { "Error" } else { "Information" }
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ActivityEntry {
    id: i64,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    short_overview: Option<String>,
    #[serde(rename = "Type")]
    kind: String,
    date: String,
    severity: &'static str,
    user_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    item_id: Option<String>,
}

/// `GET /System/ActivityLog/Entries`: Jellyfin's filters; text ones match as `%x%`; no overview is stored, so that filter finds none.
pub async fn activity(Authenticated(me): Authenticated<User>, Query(q): Query<ActivityQuery>) -> laravel::Result<Json<Page<ActivityEntry>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut query = Activity::query();
    if let Some(has) = q.has_user_id {
        query = query.filter(if has { Activity::user_id.is_not_null() } else { Activity::user_id.is_null() });
    }
    if let Some(date) = q.max_date.as_deref().map(|t| t.parse::<laravel::time::Timestamp>().map_err(|_| laravel::abort(400))).transpose()? {
        query = query.filter(Activity::created_at.le(date));
    }
    if let Some(date) = q.min_date.as_deref().map(|t| t.parse::<laravel::time::Timestamp>().map_err(|_| laravel::abort(400))).transpose()? {
        query = query.filter(Activity::created_at.ge(date));
    }
    if let Some(name) = q.name.as_deref().filter(|s| !s.is_empty()) {
        query = query.filter(Activity::name.contains(name));
    }
    if let Some(text) = q.short_overview.as_deref().filter(|s| !s.is_empty()) {
        query = query.filter(Activity::short_overview.contains(text));
    }
    if q.overview.as_deref().is_some_and(|s| !s.is_empty()) {
        query = query.filter(Activity::id.is_in(Vec::<i64>::new()));
    }
    if let Some(kind) = q.r#type.as_deref().filter(|s| !s.is_empty()) {
        query = query.filter(Activity::kind.contains(kind));
    }
    if let Some(item) = q.item_id.as_deref().and_then(larafin_ids::parse_id) {
        query = query.filter(Activity::item_id.eq(item));
    }
    if let Some(name) = q.username.as_deref().filter(|s| !s.is_empty()) {
        query = query.filter(Activity::user_id.is_in(User::query().filter(User::name.contains(name)).select_column(User::id)));
    }
    if let Some(level) = q.severity.as_deref().filter(|s| !s.is_empty()) {
        let kinds: Vec<String> = ALERTS.iter().filter(|k| severity(k) == level).map(|k| k.to_string()).collect();
        query = query.filter(if level == "Information" { Activity::kind.is_not_in(ALERTS.map(String::from).to_vec()) } else { Activity::kind.is_in(kinds) });
    }
    let total = query.clone().count().await?;
    let mut ordered = query;
    // Each field takes its order from sortOrder at its position, or the first one.
    let orders = larafin_media_source::csv(&q.sort_order);
    for (i, field) in larafin_media_source::csv(&q.sort_by).iter().enumerate() {
        let column = match field.as_str() {
            "Name" => "name",
            "ShortOverview" => "short_overview",
            "Type" => "kind",
            "DateCreated" => "created_at",
            _ => continue,
        };
        let descending = orders.get(i).or(orders.first()).is_some_and(|o| o == "Descending");
        ordered = ordered.order_by(if descending { col(column).desc() } else { col(column).asc() });
    }
    let start = q.start_index;
    let rows = ordered.order_by(Activity::id.desc()).offset(start).limit(q.limit).get().await?;
    let items: Vec<ActivityEntry> = rows.iter().map(|a| ActivityEntry { id: a.id, name: a.name.clone(), short_overview: a.short_overview.clone(), kind: a.kind.clone(), date: a.created_at.to_string(),
        severity: severity(&a.kind), user_id: a.user_id.unwrap_or_default().simple().to_string(), item_id: a.item_id.map(|i| i.simple().to_string()) }).collect();
    Ok(Json(Page { items, total_record_count: total, start_index: start, owner_id: None }))
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ActivityQuery {
    #[serde(default)]
    start_index: u64,
    #[serde(default = "hundred")]
    limit: u64,
    has_user_id: Option<bool>,
    max_date: Option<String>,
    min_date: Option<String>,
    name: Option<String>,
    overview: Option<String>,
    short_overview: Option<String>,
    r#type: Option<String>,
    item_id: Option<String>,
    username: Option<String>,
    severity: Option<String>,
    #[serde(default)]
    sort_by: String,
    #[serde(default)]
    sort_order: String,
}

fn hundred() -> u64 {
    100
}
