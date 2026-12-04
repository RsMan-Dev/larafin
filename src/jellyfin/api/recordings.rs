//! Live TV timers, series timers and recordings: what the admin books, and what the recorder wrote.

use http::StatusCode;
use laravel::config::Section;
use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::storage;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::config::server::Server;
use crate::jellyfin::api::browse::{Paged, Paging};
use crate::jellyfin::api::items;
use crate::jellyfin::live_tv::options::Options;
use crate::jellyfin::live_tv::recorder;
use crate::jellyfin::resources::{self, ItemResource};
use crate::jellyfin::shape::Shape;
use crate::models::{Channel, Genre, Item, Program, Recording, SeriesTimer, Timer, User};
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
    is_in_progress: Option<bool>,
    is_movie: Option<bool>,
    is_series: Option<bool>,
    is_kids: Option<bool>,
    is_sports: Option<bool>,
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

/// The items of the recordings libraries the user may open.
async fn recorded(user: &User) -> laravel::Result<db::Builder<Item>> {
    let libraries = Options::load().await?.ensure_libraries().await?;
    let ids: Vec<Uuid> = libraries.iter().filter(|l| items::library_allowed(user, Some(l.id))).map(|l| l.id).collect();
    Ok(Item::query().filter(Item::library_id.is_in(ids) & Item::kind.is_in(["Movie", "Episode", "Video"])))
}

/// `GET /live_tv/recordings`: as Jellyfin's `GetEmbyRecordingsAsync`, the videos of the recordings libraries, newest first.
pub async fn recordings(Authenticated(user): Authenticated<User>, Query(q): Query<RecordingQuery>, Query(shape): Query<Shape>, server: Section<Server>) -> laravel::Result<Json<Paged<ItemResource>>> {
    let mut base = recorded(&user).await?;
    for (asked, kind) in [(q.is_movie, "Movie"), (q.is_series, "Episode")] {
        match asked {
            Some(true) => base = base.filter(Item::kind.eq(kind)),
            Some(false) => base = base.filter(Item::kind.ne(kind)),
            None => {}
        }
    }
    for (asked, genres) in [(q.is_sports, &["Sports"][..]), (q.is_kids, &["Kids", "Children", "Family"][..])] {
        if asked == Some(true) {
            base = base.filter(Item::genres.exists_where(Genre::name.is_in(genres.to_vec())));
        }
    }
    if q.is_in_progress == Some(true) {
        base = base.filter(Item::path.is_in(Recording::query().filter(Recording::status.eq("InProgress")).select_column(Recording::path)));
    }
    let counted = base.clone();
    let start_index = q.start_index.unwrap_or(0);
    let found = base.order_by(Item::created_at.desc()).offset(start_index);
    let found = match q.limit {
        Some(limit) => found.limit(limit),
        None => found,
    }
    .get()
    .await?;
    let total_record_count = super::listing::total(&counted, start_index, q.limit, found.len()).await?;
    let items = super::listing::resources(&found, &user, &server.id, &shape).await?;
    Ok(Json(Paged { items, total_record_count, start_index }))
}

/// `GET /live_tv/recordings/{id}`: a recording is an item.
pub async fn recording(user: Authenticated<User>, id: Params<String>, server: Section<Server>, request: Request) -> laravel::Result<Json<items::Detail>> {
    items::show(user, id, server, request).await
}

/// `DELETE /live_tv/recordings/{id}`: the item and its file; a recording still running is stopped first.
pub async fn destroy_recording(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let item = Item::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    if let Some(recording) = Recording::first_where(Recording::path.eq(item.path.clone().unwrap_or_default())).await? {
        if let Some(timer_id) = recording.timer_id {
            recorder::stop(timer_id).await?;
        }
        recording.delete().await?;
    }
    super::deletion::remove(item).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /live_tv/recordings/folders`: the recordings libraries the user may open.
pub async fn folders(Authenticated(user): Authenticated<User>, server: Section<Server>) -> laravel::Result<Json<Paged<items::View>>> {
    let mut out = Vec::new();
    for library in Options::load().await?.ensure_libraries().await?.iter().filter(|l| items::library_allowed(&user, Some(l.id))) {
        let children = Item::query().filter(Item::library_id.eq(library.id) & Item::parent_id.is_null() & Item::owner_id.is_null()).count().await?;
        out.push(items::view(library, children as i64, &server.id));
    }
    Ok(Json(Paged { total_record_count: out.len() as u64, items: out, start_index: 0 }))
}

/// `GET /live_tv/recordings/groups` and `/series`: obsolete in Jellyfin, always empty.
pub async fn groups(Authenticated(_): Authenticated<User>) -> Json<Paged<BaseItem>> {
    Json(Paged { items: Vec::new(), total_record_count: 0, start_index: 0 })
}

/// `GET /live_tv/live_recordings/{id}/stream`: the file of the timer's recording as it is so far, as MPEG-TS.
pub async fn stream(Params(id): Params<String>) -> laravel::Result<Response> {
    let timer_id = resources::parse_id(&id).or_abort(404)?;
    let recording = Recording::first_where(Recording::timer_id.eq(timer_id) & Recording::status.eq("InProgress")).await?.or_abort(404)?;
    let bytes = storage::disk("media")?.get(&recording.path).await?;
    Ok(bytes.to_vec().with_header("content-type", "video/mp2t").into_response())
}
