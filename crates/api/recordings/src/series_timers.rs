//! The series timers an admin books, lists, reads, changes and cancels.

use laravel::db;
use laravel::http::NoContent;
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::series_timer_form::SeriesTimerInput;
use crate::series_timer_resource::{SeriesTimerResource, SeriesTimerView, series_view};
use crate::timers::time;
use larafin_db::{AdminPolicy, SeriesTimer, Timer, User};
use larafin_item_resources::Page;
use larafin_scoped::Scoped;
use larafin_settings::server_id;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SeriesTimersQuery {
    sort_by: Option<String>,
    sort_order: Option<String>,
}

/// `GET /live_tv/series_timers`
pub async fn series_timers(Authenticated(me): Authenticated<User>, Query(q): Query<SeriesTimersQuery>) -> laravel::Result<Scoped<SeriesTimerView, Page<SeriesTimerResource>>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let desc = q.sort_order.as_deref() == Some("Descending");
    // As LiveTvManager's GetSeriesTimers: by priority, which Jellyfin orders as written (inverted), or by name; no paging.
    let base = SeriesTimer::query();
    let series = match (q.sort_by.as_deref() == Some("Priority"), desc) {
        (true, true) => base.order_by(SeriesTimer::priority).order_by(SeriesTimer::name.desc()),
        (true, false) => base.order_by(SeriesTimer::priority.desc()).order_by(SeriesTimer::name),
        (false, true) => base.order_by(SeriesTimer::name.desc()),
        (false, false) => base.order_by(SeriesTimer::name),
    }
    .get()
    .await?;
    let total_record_count = series.len() as u64;
    let view = series_view(&series, server_id()).await?;
    Ok(Scoped(view, Page { items: series.into_iter().map(SeriesTimerResource).collect(), total_record_count, start_index: 0, owner_id: None }))
}

/// `POST /live_tv/series_timers`: books the timers of the programmes to come with its title.
pub async fn store_series_timer(Authenticated(me): Authenticated<User>, Valid(info): Valid<SeriesTimerInput>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::live_tv_management, ()).await?;
    let program_id = info.program_id.as_deref().and_then(larafin_ids::parse_id);
    let channel_id = info.channel_id.as_deref().and_then(larafin_ids::parse_id);
    let start_date = info.start_date.as_deref().map(time).transpose()?;
    let end_date = info.end_date.as_deref().map(time).transpose()?;
    let series = create!(SeriesTimer { channel_id, name: info.name, record_any_channel: info.record_any_channel, record_any_time: info.record_any_time, record_new_only: info.record_new_only, skip_episodes_in_library: info.skip_episodes_in_library, days: db::Json(info.days), pre_padding_seconds: info.pre_padding_seconds, post_padding_seconds: info.post_padding_seconds, keep_up_to: info.keep_up_to, keep_until: info.keep_until, priority: info.priority, start_date, end_date, program_id }).await?;
    series.schedule().await?;
    Timer::notify("SeriesTimerCreated", series.id, program_id).await?;
    Ok(NoContent)
}

/// `GET /live_tv/series_timers/{id}`
pub async fn series_timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Scoped<SeriesTimerView, SeriesTimerResource>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let series = SeriesTimer::find(larafin_ids::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let view = series_view(std::slice::from_ref(&series), server_id()).await?;
    Ok(Scoped(view, SeriesTimerResource(series)))
}

/// `POST /live_tv/series_timers/{id}`: the rule is changed, then its timers are booked again for the programmes to come.
pub async fn update_series_timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>, Valid(info): Valid<SeriesTimerInput>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::live_tv_management, ()).await?;
    let mut series = SeriesTimer::find(larafin_ids::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let channel_id = info.channel_id.as_deref().and_then(larafin_ids::parse_id);
    let start_date = info.start_date.as_deref().map(time).transpose()?;
    let end_date = info.end_date.as_deref().map(time).transpose()?;
    update!(series { channel_id, name: info.name, record_any_channel: info.record_any_channel, record_any_time: info.record_any_time, record_new_only: info.record_new_only, skip_episodes_in_library: info.skip_episodes_in_library, days: db::Json(info.days), pre_padding_seconds: info.pre_padding_seconds, post_padding_seconds: info.post_padding_seconds, keep_up_to: info.keep_up_to, keep_until: info.keep_until, priority: info.priority, start_date, end_date }).await?;
    series.schedule().await?;
    Ok(NoContent)
}

/// `DELETE /live_tv/series_timers/{id}`: its timers still to come are cancelled; its recordings stay.
pub async fn cancel_series_timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::live_tv_management, ()).await?;
    let series = SeriesTimer::find(larafin_ids::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let pending = Timer::query().filter(Timer::series_timer_id.eq(series.id) & Timer::status.eq("New"));
    let cancelled = pending.clone().get().await?;
    pending.update().status("Cancelled".to_owned()).await?;
    let series_id = series.id;
    series.delete().await?;
    for timer in &cancelled {
        timer.announce("TimerCancelled").await?;
    }
    Timer::notify("SeriesTimerCancelled", series_id, None).await?;
    Ok(NoContent)
}
