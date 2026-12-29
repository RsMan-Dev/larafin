//! The live TV timers an admin books, lists, reads, changes and cancels.

use laravel::http::NoContent;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;

use crate::timer_resource::{TimerResource, TimerView, timer_view};
use larafin_db::{AdminPolicy, Channel, Program, Timer, User};
use larafin_item_resources::Page;
use larafin_live_tv::ProgramView;
use larafin_scoped::Scoped;
use larafin_settings::server_id;

/// A timer as the dashboard sends it; the dates are RFC 3339 text.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Default)]
#[serde(rename_all = "PascalCase", default)]
#[validate(anyone)]
pub struct TimerInput {
    pub id: String,
    pub channel_id: String,
    pub program_id: Option<String>,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub pre_padding_seconds: i32,
    pub post_padding_seconds: i32,
    pub series_timer_id: Option<String>,
    pub status: String,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimerQuery {
    channel_id: Option<String>,
    series_timer_id: Option<String>,
    is_active: Option<bool>,
    is_scheduled: Option<bool>,
}

pub(crate) fn time(text: &str) -> laravel::Result<Timestamp> {
    text.parse::<Timestamp>().map_err(|_| laravel::abort(400))
}

/// `GET /live_tv/timers`: the timers by start, filtered by channel, series, and whether they are active or scheduled.
pub async fn timers(Authenticated(me): Authenticated<User>, Query(q): Query<TimerQuery>) -> laravel::Result<Scoped<(ProgramView, TimerView), Page<TimerResource>>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    // Jellyfin deletes a cancelled timer, but keeps one its series would book again.
    let mut base = Timer::query().filter(Timer::status.ne("Completed") & (Timer::status.ne("Cancelled") | Timer::series_timer_id.is_not_null()));
    if let Some(id) = q.channel_id.as_deref().and_then(larafin_ids::parse_id) {
        base = base.filter(Timer::channel_id.eq(id));
    }
    if let Some(id) = q.series_timer_id.as_deref().and_then(larafin_ids::parse_id) {
        base = base.filter(Timer::series_timer_id.eq(id));
    }
    match q.is_active {
        Some(true) => base = base.filter(Timer::status.eq("InProgress")),
        Some(false) => base = base.filter(Timer::status.ne("InProgress")),
        None => {}
    }
    match q.is_scheduled {
        Some(true) => base = base.filter(Timer::status.eq("New")),
        Some(false) => base = base.filter(Timer::status.ne("New")),
        None => {}
    }
    // Jellyfin's GetTimers takes no paging: every timer comes back, by start.
    let timers = base.order_by(Timer::start_date).get().await?;
    let total_record_count = timers.len() as u64;
    let (view, programs) = timer_view(&timers, server_id()).await?;
    Ok(Scoped((programs, view), Page { items: timers.into_iter().map(TimerResource).collect(), total_record_count, start_index: 0, owner_id: None }))
}

/// `POST /live_tv/timers`: a timer on a channel for the times given, named after the programme when there is one.
/// A programme keeps one timer: a cancelled or completed one is booked again, any other timer of it is a conflict.
pub async fn store_timer(Authenticated(me): Authenticated<User>, Valid(info): Valid<TimerInput>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::live_tv_management, ()).await?;
    let channel = Channel::find(larafin_ids::parse_id(&info.channel_id).or_abort(400)?).await?.or_abort(404)?;
    let program_id = info.program_id.as_deref().and_then(larafin_ids::parse_id);
    let booked = match program_id {
        Some(id) => Timer::query().filter(Timer::program_id.eq(id)).get().await?,
        None => Vec::new(),
    };
    if !booked.is_empty() {
        if booked.iter().any(|t| !matches!(t.status.as_str(), "Cancelled" | "Completed")) {
            return Err(laravel::abort(400));
        }
        let mut timer = booked.into_iter().next().or_abort(400)?;
        update!(timer { status: "New".to_owned() }).await?;
        return Ok(NoContent);
    }
    let program = match program_id {
        Some(id) => Program::find(id).await?,
        None => None,
    };
    let name = program.as_ref().map_or(channel.name.clone(), |p| p.title.clone());
    create!(Timer { channel_id: channel.id, program_id: program.map(|p| p.id), series_timer_id: None, name, start_date: time(&info.start_date)?, end_date: time(&info.end_date)?, pre_padding_seconds: info.pre_padding_seconds, post_padding_seconds: info.post_padding_seconds, status: "New".to_owned() }).await?.announce("TimerCreated").await?;
    Ok(NoContent)
}

/// `GET /live_tv/timers/{id}`
pub async fn timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Scoped<(ProgramView, TimerView), Option<TimerResource>>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    // Jellyfin answers an unknown timer with a 200 and a null body.
    let timer = match larafin_ids::parse_id(&id) {
        Some(id) => Timer::find(id).await?,
        None => None,
    };
    let (view, programs) = match &timer {
        Some(timer) => timer_view(std::slice::from_ref(timer), server_id()).await?,
        None => (TimerView::default(), ProgramView { server_id: server_id().to_owned(), ..Default::default() }),
    };
    Ok(Scoped((programs, view), timer.map(TimerResource)))
}

/// `POST /live_tv/timers/{id}`: the times and padding of the timer.
pub async fn update_timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>, Valid(info): Valid<TimerInput>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::live_tv_management, ()).await?;
    let mut timer = Timer::find(larafin_ids::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    // DefaultLiveTvService.UpdateTimerAsync: only the paddings change, and not while recording.
    if timer.status != "InProgress" {
        update!(timer { pre_padding_seconds: info.pre_padding_seconds, post_padding_seconds: info.post_padding_seconds }).await?;
    }
    Ok(NoContent)
}

/// `DELETE /live_tv/timers/{id}`: the timer is cancelled, and a recording of it in progress is stopped.
pub async fn cancel_timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::live_tv_management, ()).await?;
    let mut timer = Timer::find(larafin_ids::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    larafin_live_tv::recorder::stop(timer.id).await?;
    let changing = timer.status != "Cancelled";
    if changing {
        timer.announce("TimerCancelled").await?;
    }
    // As Jellyfin's CancelTimerInternal: a timer outside a series is deleted; one of a series stays, cancelled.
    if timer.series_timer_id.is_none() {
        timer.delete().await?;
    } else {
        update!(timer { status: "Cancelled".to_owned(), is_manual: true }).await?;
    }
    Ok(NoContent)
}
