//! Live TV timers, series timers and recordings: what the admin books, and what the recorder wrote.

use http::StatusCode;
use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::storage;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::jellyfin::api::browse::{Paged, Paging};
use crate::jellyfin::live_tv::recorder;
use crate::jellyfin::resources;
use crate::models::{Channel, Program, Recording, SeriesTimer, Timer, User};
use crate::policies::AdminPolicy;

/// A timer as the dashboard sends and reads it; the dates are RFC 3339 text.
#[laravel::input]
#[derive(Default, Serialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct TimerInfo {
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

/// A series timer as the dashboard sends and reads it; `Name` is the programme title it books.
#[laravel::input]
#[derive(Default, Serialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SeriesTimerInfo {
    pub id: String,
    pub channel_id: Option<String>,
    pub name: String,
    pub record_any_channel: bool,
    pub record_new_only: bool,
    pub days: Vec<String>,
    pub pre_padding_seconds: i32,
    pub post_padding_seconds: i32,
    pub keep_up_to: i32,
}

/// A recording as an item of the library.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct RecordingInfo {
    id: String,
    name: String,
    #[serde(rename = "Type")]
    kind: &'static str,
    media_type: &'static str,
    channel_id: Option<String>,
    start_date: String,
    end_date: String,
    status: String,
}

/// A folder or a series of recordings, as a minimal `BaseItemDto`.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct BaseItem {
    id: String,
    name: String,
    #[serde(rename = "Type")]
    kind: &'static str,
    media_type: &'static str,
    is_folder: bool,
}

#[laravel::query]
pub struct TimerQuery {
    channel_id: Option<String>,
    series_timer_id: Option<String>,
    is_active: Option<bool>,
    is_scheduled: Option<bool>,
    start_index: Option<u64>,
    limit: Option<u64>,
}

#[laravel::query]
pub struct RecordingQuery {
    channel_id: Option<String>,
    series_timer_id: Option<String>,
    is_in_progress: Option<bool>,
    start_index: Option<u64>,
    limit: Option<u64>,
}

#[laravel::query]
pub struct DefaultsQuery {
    program_id: Option<String>,
}

fn time(text: &str) -> laravel::Result<Timestamp> {
    text.parse::<Timestamp>().map_err(|_| laravel::abort(400))
}

fn timer_info(t: &Timer) -> TimerInfo {
    TimerInfo {
        id: t.id.simple().to_string(),
        channel_id: t.channel_id.simple().to_string(),
        program_id: t.program_id.map(|p| p.simple().to_string()),
        name: t.name.clone(),
        start_date: t.start_date.to_string(),
        end_date: t.end_date.to_string(),
        pre_padding_seconds: t.pre_padding_seconds,
        post_padding_seconds: t.post_padding_seconds,
        series_timer_id: t.series_timer_id.map(|s| s.simple().to_string()),
        status: t.status.clone(),
    }
}

fn series_info(s: &SeriesTimer) -> SeriesTimerInfo {
    SeriesTimerInfo {
        id: s.id.simple().to_string(),
        channel_id: s.channel_id.map(|c| c.simple().to_string()),
        name: s.name.clone(),
        record_any_channel: s.record_any_channel,
        record_new_only: s.record_new_only,
        days: s.days.to_vec(),
        pre_padding_seconds: s.pre_padding_seconds,
        post_padding_seconds: s.post_padding_seconds,
        keep_up_to: s.keep_up_to,
    }
}

fn recording_info(r: &Recording) -> RecordingInfo {
    RecordingInfo {
        id: r.id.simple().to_string(),
        name: r.name.clone(),
        kind: "Recording",
        media_type: "Video",
        channel_id: r.channel_id.map(|c| c.simple().to_string()),
        start_date: r.start_date.to_string(),
        end_date: r.end_date.to_string(),
        status: r.status.clone(),
    }
}

/// `GET /live_tv/timers`: the timers by start, filtered by channel, series, and whether they are active or scheduled.
pub async fn timers(Authenticated(_): Authenticated<User>, Query(q): Query<TimerQuery>) -> laravel::Result<Json<Paged<TimerInfo>>> {
    let mut base = Timer::query();
    if let Some(id) = q.channel_id.as_deref().and_then(resources::parse_id) {
        base = base.filter(Timer::channel_id.eq(id));
    }
    if let Some(id) = q.series_timer_id.as_deref().and_then(resources::parse_id) {
        base = base.filter(Timer::series_timer_id.eq(id));
    }
    if q.is_active == Some(true) {
        base = base.filter(Timer::status.is_in(["New", "InProgress"]));
    }
    if q.is_scheduled == Some(true) {
        base = base.filter(Timer::status.eq("New"));
    }
    let counted = base.clone();
    let start_index = q.start_index.unwrap_or(0);
    let found = base.order_by(Timer::start_date).offset(start_index);
    let timers = match q.limit {
        Some(limit) => found.limit(limit),
        None => found,
    }
    .get()
    .await?;
    let total_record_count = super::listing::total(&counted, start_index, q.limit, timers.len()).await?;
    Ok(Json(Paged { items: timers.iter().map(timer_info).collect(), total_record_count, start_index }))
}

/// `POST /live_tv/timers`: a timer on a channel for the times given, named after the programme when there is one.
pub async fn store_timer(Authenticated(me): Authenticated<User>, request: Request) -> laravel::Result<Json<TimerInfo>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let info: TimerInfo = request.parse()?;
    let channel = Channel::find(resources::parse_id(&info.channel_id).or_abort(400)?).await?.or_abort(404)?;
    let program = match info.program_id.as_deref().and_then(resources::parse_id) {
        Some(id) => Program::find(id).await?,
        None => None,
    };
    let name = program.as_ref().map_or(channel.name.clone(), |p| p.title.clone());
    let timer = create!(Timer { channel_id: channel.id, program_id: program.map(|p| p.id), series_timer_id: None, name, start_date: time(&info.start_date)?, end_date: time(&info.end_date)?, pre_padding_seconds: info.pre_padding_seconds, post_padding_seconds: info.post_padding_seconds, status: "New".to_owned() }).await?;
    Ok(Json(timer_info(&timer)))
}

/// `GET /live_tv/timers/defaults?programId=`: without a programme, Jellyfin's series defaults (every day, new episodes only, no padding);
/// with one, a timer for the programme, with the programme's name and times and no padding.
pub async fn timer_defaults(Authenticated(_): Authenticated<User>, Query(q): Query<DefaultsQuery>) -> laravel::Result<Response> {
    let Some(program_id) = q.program_id.filter(|id| !id.is_empty()) else {
        let days = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"].map(str::to_owned).to_vec();
        return Ok(Json(SeriesTimerInfo { record_new_only: true, days, ..Default::default() }).into_response());
    };
    let program = Program::find(resources::parse_id(&program_id).or_abort(404)?).await?.or_abort(404)?;
    Ok(Json(TimerInfo {
        channel_id: program.channel_id.simple().to_string(),
        program_id: Some(program.id.simple().to_string()),
        name: program.title,
        start_date: program.start_date.to_string(),
        end_date: program.end_date.to_string(),
        ..Default::default()
    }).into_response())
}

/// `GET /live_tv/timers/{id}`
pub async fn timer(Authenticated(_): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Option<TimerInfo>>> {
    // Jellyfin answers an unknown timer with a 200 and a null body.
    let timer = match resources::parse_id(&id) {
        Some(id) => Timer::find(id).await?,
        None => None,
    };
    Ok(Json(timer.as_ref().map(timer_info)))
}

/// `POST /live_tv/timers/{id}`: the times and padding of the timer.
pub async fn update_timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>, request: Request) -> laravel::Result<Json<TimerInfo>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut timer = Timer::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let info: TimerInfo = request.parse()?;
    update!(timer { name: info.name, start_date: time(&info.start_date)?, end_date: time(&info.end_date)?, pre_padding_seconds: info.pre_padding_seconds, post_padding_seconds: info.post_padding_seconds }).await?;
    Ok(Json(timer_info(&timer)))
}

/// `DELETE /live_tv/timers/{id}`: the timer is cancelled, and a recording of it in progress is stopped.
pub async fn cancel_timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut timer = Timer::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    recorder::stop(timer.id).await?;
    update!(timer { status: "Cancelled".to_owned() }).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /live_tv/series_timers`
pub async fn series_timers(Authenticated(_): Authenticated<User>, Query(page): Query<Paging>) -> laravel::Result<Json<Paged<SeriesTimerInfo>>> {
    let base = SeriesTimer::query();
    let counted = base.clone();
    let start_index = page.start_index.unwrap_or(0);
    let found = base.order_by(SeriesTimer::name).offset(start_index);
    let series = match page.limit {
        Some(limit) => found.limit(limit),
        None => found,
    }
    .get()
    .await?;
    let total_record_count = super::listing::total(&counted, start_index, page.limit, series.len()).await?;
    Ok(Json(Paged { items: series.iter().map(series_info).collect(), total_record_count, start_index }))
}

/// `POST /live_tv/series_timers`: books the timers of the programmes to come with its title.
pub async fn store_series_timer(Authenticated(me): Authenticated<User>, request: Request) -> laravel::Result<Json<SeriesTimerInfo>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let info: SeriesTimerInfo = request.parse()?;
    let channel_id = info.channel_id.as_deref().and_then(resources::parse_id);
    let series = create!(SeriesTimer { channel_id, name: info.name, record_any_channel: info.record_any_channel, record_new_only: info.record_new_only, days: db::Json(info.days), pre_padding_seconds: info.pre_padding_seconds, post_padding_seconds: info.post_padding_seconds, keep_up_to: info.keep_up_to }).await?;
    series.schedule().await?;
    Ok(Json(series_info(&series)))
}

/// `GET /live_tv/series_timers/{id}`
pub async fn series_timer(Authenticated(_): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<SeriesTimerInfo>> {
    let series = SeriesTimer::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    Ok(Json(series_info(&series)))
}

/// `POST /live_tv/series_timers/{id}`: the rule is changed, then its timers are booked again for the programmes to come.
pub async fn update_series_timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>, request: Request) -> laravel::Result<Json<SeriesTimerInfo>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut series = SeriesTimer::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let info: SeriesTimerInfo = request.parse()?;
    let channel_id = info.channel_id.as_deref().and_then(resources::parse_id);
    update!(series { channel_id, name: info.name, record_any_channel: info.record_any_channel, record_new_only: info.record_new_only, days: db::Json(info.days), pre_padding_seconds: info.pre_padding_seconds, post_padding_seconds: info.post_padding_seconds, keep_up_to: info.keep_up_to }).await?;
    series.schedule().await?;
    Ok(Json(series_info(&series)))
}

/// `DELETE /live_tv/series_timers/{id}`: its timers still to come are cancelled; its recordings stay.
pub async fn cancel_series_timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let series = SeriesTimer::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    Timer::query().filter(Timer::series_timer_id.eq(series.id) & Timer::status.eq("New")).update().status("Cancelled".to_owned()).await?;
    series.delete().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /live_tv/recordings`: the recordings by start, filtered by channel, series and whether they are in progress.
pub async fn recordings(Authenticated(_): Authenticated<User>, Query(q): Query<RecordingQuery>) -> laravel::Result<Json<Paged<RecordingInfo>>> {
    let mut base = Recording::query();
    if let Some(id) = q.channel_id.as_deref().and_then(resources::parse_id) {
        base = base.filter(Recording::channel_id.eq(id));
    }
    if let Some(id) = q.series_timer_id.as_deref().and_then(resources::parse_id) {
        base = base.filter(Recording::series_timer_id.eq(id));
    }
    match q.is_in_progress {
        Some(true) => base = base.filter(Recording::status.eq("InProgress")),
        Some(false) => base = base.filter(Recording::status.eq("Completed")),
        None => {}
    }
    let counted = base.clone();
    let start_index = q.start_index.unwrap_or(0);
    let found = base.order_by(Recording::start_date).offset(start_index);
    let recordings = match q.limit {
        Some(limit) => found.limit(limit),
        None => found,
    }
    .get()
    .await?;
    let total_record_count = super::listing::total(&counted, start_index, q.limit, recordings.len()).await?;
    Ok(Json(Paged { items: recordings.iter().map(recording_info).collect(), total_record_count, start_index }))
}

/// `GET /live_tv/recordings/{id}`
pub async fn recording(Authenticated(_): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<RecordingInfo>> {
    let recording = Recording::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    Ok(Json(recording_info(&recording)))
}

/// `DELETE /live_tv/recordings/{id}`: the file on the media disk goes with the recording.
pub async fn destroy_recording(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let recording = Recording::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    recorder::remove(recording).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /live_tv/recordings/folders`: one folder, when there is any recording.
pub async fn folders(Authenticated(_): Authenticated<User>) -> laravel::Result<Json<Paged<BaseItem>>> {
    let any = Recording::query().count().await? > 0;
    let folder = BaseItem { id: Uuid::nil().simple().to_string(), name: "Recordings".to_owned(), kind: "Folder", media_type: "Unknown", is_folder: true };
    let items = if any { vec![folder] } else { Vec::new() };
    Ok(Json(Paged { total_record_count: items.len() as u64, items, start_index: 0 }))
}

/// `GET /live_tv/recordings/groups`: recordings are not grouped, so there are none.
pub async fn groups(Authenticated(_): Authenticated<User>) -> Json<Paged<BaseItem>> {
    Json(Paged { items: Vec::new(), total_record_count: 0, start_index: 0 })
}

/// `GET /live_tv/recordings/series`: one item per series timer that has recordings.
pub async fn series(Authenticated(_): Authenticated<User>) -> laravel::Result<Json<Paged<BaseItem>>> {
    let items: Vec<BaseItem> = SeriesTimer::query()
        .filter(SeriesTimer::id.is_in(Recording::query().select_column(Recording::series_timer_id)))
        .order_by(SeriesTimer::name)
        .get()
        .await?
        .into_iter()
        .map(|series| BaseItem { id: series.id.simple().to_string(), name: series.name, kind: "Series", media_type: "Video", is_folder: true })
        .collect();
    Ok(Json(Paged { total_record_count: items.len() as u64, items, start_index: 0 }))
}

/// `GET /live_tv/live_recordings/{id}/stream`: the file as it is so far, as MPEG-TS.
pub async fn stream(Authenticated(_): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let recording = Recording::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let bytes = storage::disk("media")?.get(&recording.path).await?;
    Ok(bytes.to_vec().with_header("content-type", "video/mp2t").into_response())
}
