//! Live TV timers, series timers and recordings: what the admin books, and what the recorder wrote.

use std::collections::HashMap;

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
use crate::jellyfin::api::live_tv::{ProgramResource, logo_tag, program_resource};
use crate::jellyfin::live_tv::options::Options;
use crate::jellyfin::live_tv::recorder;
use crate::jellyfin::resources::{self, ItemResource};
use crate::jellyfin::shape::Shape;
use crate::models::{Channel, Genre, Item, Program, Recording, SeriesTimer, Timer, User};
use crate::policies::AdminPolicy;

/// A timer as the dashboard sends and reads it; the dates are RFC 3339 text. The fields that are only read are not taken back.
#[laravel::input]
#[derive(Default, Serialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct TimerInfo {
    pub id: String,
    #[serde(skip_deserializing)]
    pub server_id: String,
    #[serde(rename = "Type", skip_deserializing)]
    pub kind: &'static str,
    pub channel_id: String,
    #[serde(skip_deserializing)]
    pub channel_name: String,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub channel_primary_image_tag: Option<String>,
    pub program_id: Option<String>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub program_info: Option<ProgramResource>,
    pub name: String,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
    pub start_date: String,
    pub end_date: String,
    #[serde(skip_deserializing)]
    pub run_time_ticks: i64,
    pub pre_padding_seconds: i32,
    pub post_padding_seconds: i32,
    #[serde(skip_deserializing)]
    pub is_pre_padding_required: bool,
    #[serde(skip_deserializing)]
    pub is_post_padding_required: bool,
    pub series_timer_id: Option<String>,
    pub status: String,
    #[serde(skip_deserializing)]
    pub service_name: &'static str,
    #[serde(skip_deserializing)]
    pub keep_until: String,
    #[serde(skip_deserializing)]
    pub priority: i32,
}

/// A series timer as the dashboard sends and reads it; `Name` is the programme title it books.
#[laravel::input]
#[derive(Default, Serialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct SeriesTimerInfo {
    pub id: String,
    #[serde(skip_deserializing)]
    pub server_id: String,
    #[serde(rename = "Type", skip_deserializing)]
    pub kind: &'static str,
    pub channel_id: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(skip_deserializing)]
    pub service_name: &'static str,
    #[serde(skip_deserializing)]
    pub is_pre_padding_required: bool,
    #[serde(skip_deserializing)]
    pub is_post_padding_required: bool,
    pub record_any_channel: bool,
    #[serde(default = "yes")]
    pub record_any_time: bool,
    pub record_new_only: bool,
    pub skip_episodes_in_library: bool,
    pub days: Vec<String>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub day_pattern: Option<&'static str>,
    pub pre_padding_seconds: i32,
    pub post_padding_seconds: i32,
    #[serde(default = "until_deleted")]
    pub keep_until: String,
    pub keep_up_to: i32,
    pub priority: i32,
    pub start_date: Option<String>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub end_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program_id: Option<String>,
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
}

/// .NET's `DateTime.MinValue`, what a timer without a programme starts and ends at.
const NO_DATE: &str = "0001-01-01T00:00:00.0000000Z";

const ALL_DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

fn yes() -> bool {
    true
}

fn until_deleted() -> String {
    "UntilDeleted".to_owned()
}

/// Jellyfin's `DayPattern` of a rule: every day, the weekdays or the weekend, and nothing else.
fn day_pattern(days: &[String]) -> Option<&'static str> {
    let exactly = |set: &[&str]| days.len() == set.len() && set.iter().all(|d| days.iter().any(|x| x == d));
    [("Daily", &ALL_DAYS[..]), ("Weekdays", &["Monday", "Tuesday", "Wednesday", "Thursday", "Friday"][..]), ("Weekends", &["Saturday", "Sunday"][..])]
        .into_iter()
        .find(|(_, set)| exactly(set))
        .map(|(pattern, _)| pattern)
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

/// The timers as `TimerInfo`s; their channels and programmes are loaded in one query each.
async fn timer_infos(timers: &[Timer], server_id: &str) -> laravel::Result<Vec<TimerInfo>> {
    let channel_ids: Vec<Uuid> = timers.iter().map(|t| t.channel_id).collect();
    let program_ids: Vec<Uuid> = timers.iter().filter_map(|t| t.program_id).collect();
    let channels: HashMap<Uuid, Channel> = Channel::query().filter(Channel::id.is_in(channel_ids)).get().await?.into_iter().map(|c| (c.id, c)).collect();
    let programs: HashMap<Uuid, Program> = Program::query().filter(Program::id.is_in(program_ids)).get().await?.into_iter().map(|p| (p.id, p)).collect();
    Ok(timers
        .iter()
        .map(|t| {
            let channel = channels.get(&t.channel_id);
            let program = t.program_id.and_then(|id| programs.get(&id));
            let program_info = program.map(|p| {
                let mut info = program_resource(p, server_id);
                info.timer_id = Some(t.id.simple().to_string());
                info.series_timer_id = t.series_timer_id.map(|s| s.simple().to_string());
                info.status = Some(t.status.clone()).filter(|s| s != "Cancelled" && s != "Error");
                info
            });
            TimerInfo {
                id: t.id.simple().to_string(),
                server_id: server_id.to_owned(),
                kind: "Timer",
                channel_id: t.channel_id.simple().to_string(),
                channel_name: channel.map(|c| c.name.clone()).unwrap_or_default(),
                channel_primary_image_tag: channel.and_then(|c| c.logo.as_deref()).map(logo_tag),
                program_id: t.program_id.map(|p| p.simple().to_string()),
                program_info,
                name: t.name.clone(),
                overview: program.and_then(|p| p.overview.clone()),
                start_date: t.start_date.to_string(),
                end_date: t.end_date.to_string(),
                run_time_ticks: (t.end_date.as_second() - t.start_date.as_second()) * 10_000_000,
                pre_padding_seconds: t.pre_padding_seconds,
                post_padding_seconds: t.post_padding_seconds,
                is_pre_padding_required: false,
                is_post_padding_required: false,
                series_timer_id: t.series_timer_id.map(|s| s.simple().to_string()),
                status: t.status.clone(),
                service_name: "Emby",
                keep_until: t.keep_until.clone(),
                priority: t.priority,
            }
        })
        .collect())
}

async fn timer_info(t: &Timer, server_id: &str) -> laravel::Result<TimerInfo> {
    Ok(timer_infos(std::slice::from_ref(t), server_id).await?.remove(0))
}

fn series_info(s: &SeriesTimer, server_id: &str) -> SeriesTimerInfo {
    SeriesTimerInfo {
        id: s.id.simple().to_string(),
        server_id: server_id.to_owned(),
        kind: "SeriesTimer",
        service_name: "Emby",
        channel_id: s.channel_id.map(|c| c.simple().to_string()),
        name: s.name.clone(),
        record_any_channel: s.record_any_channel,
        record_any_time: s.record_any_time,
        record_new_only: s.record_new_only,
        skip_episodes_in_library: s.skip_episodes_in_library,
        days: s.days.to_vec(),
        day_pattern: day_pattern(&s.days),
        pre_padding_seconds: s.pre_padding_seconds,
        post_padding_seconds: s.post_padding_seconds,
        keep_until: s.keep_until.clone(),
        keep_up_to: s.keep_up_to,
        priority: s.priority,
        start_date: s.start_date.map(|d| d.to_string()),
        ..Default::default()
    }
}

/// `GET /live_tv/timers`: the timers by start, filtered by channel, series, and whether they are active or scheduled.
pub async fn timers(Authenticated(_): Authenticated<User>, Query(q): Query<TimerQuery>, server: Section<Server>) -> laravel::Result<Json<Paged<TimerInfo>>> {
    let mut base = Timer::query().filter(Timer::status.ne("Completed"));
    if let Some(id) = q.channel_id.as_deref().and_then(resources::parse_id) {
        base = base.filter(Timer::channel_id.eq(id));
    }
    if let Some(id) = q.series_timer_id.as_deref().and_then(resources::parse_id) {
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
    Ok(Json(Paged { items: timer_infos(&timers, &server.id).await?, total_record_count, start_index }))
}

/// `POST /live_tv/timers`: a timer on a channel for the times given, named after the programme when there is one.
/// A programme keeps one timer: a cancelled or completed one is booked again, any other timer of it is a conflict.
pub async fn store_timer(Authenticated(me): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let info: TimerInfo = request.parse()?;
    let channel = Channel::find(resources::parse_id(&info.channel_id).or_abort(400)?).await?.or_abort(404)?;
    let program_id = info.program_id.as_deref().and_then(resources::parse_id);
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
        return Ok(StatusCode::NO_CONTENT);
    }
    let program = match program_id {
        Some(id) => Program::find(id).await?,
        None => None,
    };
    let name = program.as_ref().map_or(channel.name.clone(), |p| p.title.clone());
    create!(Timer { channel_id: channel.id, program_id: program.map(|p| p.id), series_timer_id: None, name, start_date: time(&info.start_date)?, end_date: time(&info.end_date)?, pre_padding_seconds: info.pre_padding_seconds, post_padding_seconds: info.post_padding_seconds, status: "New".to_owned() }).await?.announce("TimerCreated").await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /live_tv/timers/defaults?programId=`: Jellyfin's series defaults (every day, new episodes only, the padding of the options),
/// and with a programme, its name, times and channel, and the rule for it.
pub async fn timer_defaults(Authenticated(_): Authenticated<User>, Query(q): Query<DefaultsQuery>, server: Section<Server>) -> laravel::Result<Json<SeriesTimerInfo>> {
    let options = Options::load().await?;
    // Jellyfin's ids are MD5s of the service name, the external id and a version: with no external id, always this one.
    let defaults = SeriesTimerInfo {
        id: "eb075d6a62e2edc6b764a304633d33c0".to_owned(),
        server_id: server.id.clone(),
        kind: "SeriesTimer",
        service_name: "Emby",
        channel_id: Some(Uuid::nil().simple().to_string()),
        start_date: Some(NO_DATE.to_owned()),
        end_date: Some(NO_DATE.to_owned()),
        record_any_time: true,
        record_new_only: true,
        skip_episodes_in_library: true,
        days: ALL_DAYS.map(str::to_owned).to_vec(),
        day_pattern: Some("Daily"),
        pre_padding_seconds: options.pre_padding_seconds.max(0),
        post_padding_seconds: options.post_padding_seconds.max(0),
        keep_until: until_deleted(),
        ..Default::default()
    };
    let Some(program_id) = q.program_id.filter(|id| !id.is_empty()) else {
        return Ok(Json(defaults));
    };
    let program = Program::find(resources::parse_id(&program_id).or_abort(404)?).await?.or_abort(404)?;
    Ok(Json(SeriesTimerInfo {
        channel_id: Some(program.channel_id.simple().to_string()),
        program_id: Some(program.id.simple().to_string()),
        name: program.title.clone(),
        start_date: Some(program.start_date.to_string()),
        end_date: Some(program.end_date.to_string()),
        overview: program.overview.clone(),
        record_new_only: !program.is_repeat,
        skip_episodes_in_library: !program.is_repeat,
        ..defaults
    }))
}

/// `GET /live_tv/timers/{id}`
pub async fn timer(Authenticated(_): Authenticated<User>, Params(id): Params<String>, server: Section<Server>) -> laravel::Result<Json<Option<TimerInfo>>> {
    // Jellyfin answers an unknown timer with a 200 and a null body.
    let timer = match resources::parse_id(&id) {
        Some(id) => Timer::find(id).await?,
        None => None,
    };
    Ok(Json(match timer {
        Some(timer) => Some(timer_info(&timer, &server.id).await?),
        None => None,
    }))
}

/// `POST /live_tv/timers/{id}`: the times and padding of the timer.
pub async fn update_timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>, request: Request) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut timer = Timer::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let info: TimerInfo = request.parse()?;
    // DefaultLiveTvService.UpdateTimerAsync: only the paddings change, and not while recording.
    if timer.status != "InProgress" {
        update!(timer { pre_padding_seconds: info.pre_padding_seconds, post_padding_seconds: info.post_padding_seconds }).await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /live_tv/timers/{id}`: the timer is cancelled, and a recording of it in progress is stopped.
pub async fn cancel_timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut timer = Timer::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    recorder::stop(timer.id).await?;
    let changing = timer.status != "Cancelled";
    update!(timer { status: "Cancelled".to_owned() }).await?;
    if changing {
        timer.announce("TimerCancelled").await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /live_tv/series_timers`
pub async fn series_timers(Authenticated(_): Authenticated<User>, Query(page): Query<Paging>, server: Section<Server>) -> laravel::Result<Json<Paged<SeriesTimerInfo>>> {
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
    Ok(Json(Paged { items: series.iter().map(|s| series_info(s, &server.id)).collect(), total_record_count, start_index }))
}

/// `POST /live_tv/series_timers`: books the timers of the programmes to come with its title.
pub async fn store_series_timer(Authenticated(me): Authenticated<User>, request: Request) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let info: SeriesTimerInfo = request.parse()?;
    let program_id = info.program_id.as_deref().and_then(resources::parse_id);
    let channel_id = info.channel_id.as_deref().and_then(resources::parse_id);
    let start_date = info.start_date.as_deref().map(time).transpose()?;
    let series = create!(SeriesTimer { channel_id, name: info.name, record_any_channel: info.record_any_channel, record_any_time: info.record_any_time, record_new_only: info.record_new_only, skip_episodes_in_library: info.skip_episodes_in_library, days: db::Json(info.days), pre_padding_seconds: info.pre_padding_seconds, post_padding_seconds: info.post_padding_seconds, keep_up_to: info.keep_up_to, keep_until: info.keep_until, priority: info.priority, start_date }).await?;
    series.schedule().await?;
    Timer::notify("SeriesTimerCreated", series.id, program_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /live_tv/series_timers/{id}`
pub async fn series_timer(Authenticated(_): Authenticated<User>, Params(id): Params<String>, server: Section<Server>) -> laravel::Result<Json<SeriesTimerInfo>> {
    let series = SeriesTimer::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    Ok(Json(series_info(&series, &server.id)))
}

/// `POST /live_tv/series_timers/{id}`: the rule is changed, then its timers are booked again for the programmes to come.
pub async fn update_series_timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>, request: Request) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut series = SeriesTimer::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let info: SeriesTimerInfo = request.parse()?;
    let channel_id = info.channel_id.as_deref().and_then(resources::parse_id);
    let start_date = info.start_date.as_deref().map(time).transpose()?;
    update!(series { channel_id, name: info.name, record_any_channel: info.record_any_channel, record_any_time: info.record_any_time, record_new_only: info.record_new_only, skip_episodes_in_library: info.skip_episodes_in_library, days: db::Json(info.days), pre_padding_seconds: info.pre_padding_seconds, post_padding_seconds: info.post_padding_seconds, keep_up_to: info.keep_up_to, keep_until: info.keep_until, priority: info.priority, start_date }).await?;
    series.schedule().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /live_tv/series_timers/{id}`: its timers still to come are cancelled; its recordings stay.
pub async fn cancel_series_timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let series = SeriesTimer::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let pending = Timer::query().filter(Timer::series_timer_id.eq(series.id) & Timer::status.eq("New"));
    let cancelled = pending.clone().get().await?;
    pending.update().status("Cancelled".to_owned()).await?;
    let series_id = series.id;
    series.delete().await?;
    for timer in &cancelled {
        timer.announce("TimerCancelled").await?;
    }
    Timer::notify("SeriesTimerCancelled", series_id, None).await?;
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
    // Jellyfin gathers the genres of both flags into one list: a recording with any of them matches.
    let genres: Vec<&str> = [(q.is_sports, &["Sports"][..]), (q.is_kids, &["Kids", "Children", "Family"][..])].into_iter().filter(|(asked, _)| *asked == Some(true)).flat_map(|(_, g)| g.iter().copied()).collect();
    if !genres.is_empty() {
        base = base.filter(Item::genres.exists_where(Genre::name.is_in(genres)));
    }
    if q.is_in_progress == Some(true) {
        base = base.filter(Item::path.is_in(Recording::query().filter(Recording::status.eq("InProgress")).select_column(Recording::path)));
    }
    let counted = base.clone();
    let start_index = q.start_index.unwrap_or(0);
    let found = base.order_by(Item::created_at.desc()).offset(start_index);
    let mut found = match q.limit {
        Some(limit) => found.limit(limit),
        None => found,
    }
    .get()
    .await?;
    let total_record_count = super::listing::total(&counted, start_index, q.limit, found.len()).await?;
    let items = super::listing::resources(&mut found, &user, &server.id, &shape).await?;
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
