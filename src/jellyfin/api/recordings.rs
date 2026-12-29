//! Live TV timers, series timers and recordings: what the admin books, and what the recorder wrote.

use crate::jellyfin::api::users::UserChoice;
use laravel::validation::Valid;
use std::collections::HashMap;

use laravel::http::NoContent;
use laravel::db;
use laravel::model::{create, update};
use larafin_openapi::UseApi;
use laravel::prelude::*;
use larafin_json::Json;
use laravel::storage;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use larafin_macros::serialize_extension;
use serde::Serialize;

use crate::jellyfin::scoped::{Scope, Scoped};
use crate::jellyfin::item_attributes::{ItemResource, ItemView};
use larafin_settings::server_id;
use crate::jellyfin::api::listing::Page;
use crate::jellyfin::api::items;
use crate::jellyfin::api::live_tv::{ProgramResource, ProgramView, logo_tag};
use crate::jellyfin::item_attributes::ticks_text;
use crate::jellyfin::live_tv::options::Options;
use crate::jellyfin::live_tv::recorder;
use crate::jellyfin::media;
use crate::jellyfin::resources;
use crate::jellyfin::shape::Shape;
use crate::models::{Channel, Genre, Item, Program, Recording, SeriesTimer, Timer, User};
use crate::policies::AdminPolicy;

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

/// A series timer as the dashboard sends it and as Jellyfin's form shows it; `Name` is the programme title it books.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[larafin_macros::extend_serialize]
#[derive(Serialize)]
#[serde(rename_all = "PascalCase", default)]
#[validate(anyone)]
pub struct SeriesTimerInput {
    pub id: String,
    #[serde(skip_serializing)]
    pub channel_id: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub name: String,
    pub record_any_channel: bool,
    pub record_any_time: bool,
    pub record_new_only: bool,
    pub skip_episodes_in_library: bool,
    pub days: Vec<String>,
    pub pre_padding_seconds: i32,
    pub post_padding_seconds: i32,
    pub keep_until: String,
    pub keep_up_to: i32,
    pub priority: i32,
    #[serde(skip_serializing)]
    pub start_date: Option<String>,
    #[serde(skip_serializing)]
    pub end_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program_id: Option<String>,
}

/// .NET's `DateTime.MinValue`, what a timer without a programme starts and ends at.
const NO_DATE: &str = "0001-01-01T00:00:00.0000000Z";

const ALL_DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

impl Default for SeriesTimerInput {
    fn default() -> Self {
        Self {
            // Jellyfin's ids are MD5s of the service name, the external id and a version: with no external id, always this one.
            id: Uuid::from_u128(0xeb075d6a62e2edc6b764a304633d33c0).simple().to_string(),
            channel_id: None,
            name: String::new(),
            record_any_channel: false,
            record_any_time: true,
            record_new_only: true,
            skip_episodes_in_library: true,
            days: ALL_DAYS.map(str::to_owned).to_vec(),
            pre_padding_seconds: 0,
            post_padding_seconds: 0,
            keep_until: "UntilDeleted".to_owned(),
            keep_up_to: 0,
            priority: 0,
            start_date: None,
            end_date: None,
            program_id: None,
        }
    }
}

impl SeriesTimerInput {
    /// Jellyfin's defaults for a rule: every day, new episodes only, and the padding of the options.
    pub fn defaults(options: &Options) -> Self {
        Self { pre_padding_seconds: options.pre_padding_seconds.max(0), post_padding_seconds: options.post_padding_seconds.max(0), ..Default::default() }
    }
}

/// What the series timer form response knows beyond its rule: the server, and the programme it is for.
#[derive(Default)]
pub struct SeriesTimerForm {
    server_id: String,
    program: Option<Program>,
    channel_name: Option<String>,
}

impl SeriesTimerForm {
    pub fn visible(&self, _: &str) -> bool {
        true
    }
}

#[serialize_extension(view = SeriesTimerForm, model = SeriesTimerInput, rename_all = "PascalCase", schema = "SeriesTimerDefaults")]
impl SeriesTimerInputResource {
    #[append]
    fn server_id(&self, view: &SeriesTimerForm) -> String {
        view.server_id.clone()
    }

    #[append(rename = "Type")]
    fn kind(&self) -> &'static str {
        "SeriesTimer"
    }

    #[append]
    fn service_name(&self) -> &'static str {
        "Emby"
    }

    #[append]
    fn is_pre_padding_required(&self) -> bool {
        false
    }

    #[append]
    fn is_post_padding_required(&self) -> bool {
        false
    }

    #[append]
    fn day_pattern(&self) -> Option<&'static str> {
        day_pattern(&self.days)
    }

    #[append(rename = "ChannelId")]
    fn channel_text(&self) -> String {
        self.channel_id.clone().unwrap_or_else(|| Uuid::nil().simple().to_string())
    }

    #[append(rename = "StartDate")]
    fn start_text(&self) -> &str {
        self.start_date.as_deref().unwrap_or(NO_DATE)
    }

    #[append(rename = "EndDate")]
    fn end_text(&self, view: &SeriesTimerForm) -> String {
        view.program.as_ref().map_or_else(|| NO_DATE.to_owned(), |p| ticks_text(&p.end_date))
    }

    #[append(when)]
    fn channel_name(&self, view: &SeriesTimerForm) -> Option<String> {
        view.channel_name.clone()
    }

    #[append]
    fn overview(&self, view: &SeriesTimerForm) -> Option<String> {
        view.program.as_ref()?.overview.clone()
    }

    #[append]
    fn image_tags(&self) -> HashMap<&'static str, String> {
        HashMap::new()
    }

    #[append(when)]
    fn external_program_id(&self) -> Option<&str> {
        self.program_id.as_deref()
    }
}

/// Jellyfin's `DayPattern` of a rule: every day, the weekdays or the weekend, and nothing else.
fn day_pattern(days: &[String]) -> Option<&'static str> {
    let exactly = |set: &[&str]| days.len() == set.len() && set.iter().all(|d| days.iter().any(|x| x == d));
    [("Daily", &ALL_DAYS[..]), ("Weekdays", &["Monday", "Tuesday", "Wednesday", "Thursday", "Friday"][..]), ("Weekends", &["Saturday", "Sunday"][..])]
        .into_iter()
        .find(|(_, set)| exactly(set))
        .map(|(pattern, _)| pattern)
}

/// A folder or a series of recordings, in Jellyfin's minimal form.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct MinimalItem {
    id: String,
    name: String,
    #[serde(rename = "Type")]
    kind: &'static str,
    media_type: &'static str,
    is_folder: bool,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SeriesTimersQuery {
    sort_by: Option<String>,
    sort_order: Option<String>,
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

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecordingQuery {
    #[serde(default)]
    is_in_progress: bool,
    is_movie: Option<bool>,
    is_series: Option<bool>,
    #[serde(default)]
    is_kids: bool,
    #[serde(default)]
    is_sports: bool,
    #[serde(default)]
    start_index: u64,
    limit: Option<u64>,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DefaultsQuery {
    program_id: Option<String>,
}

fn time(text: &str) -> laravel::Result<Timestamp> {
    text.parse::<Timestamp>().map_err(|_| laravel::abort(400))
}

/// What a timer response knows beyond the timers: the server, and the channels and programmes they name.
#[derive(Default)]
pub struct TimerView {
    server_id: String,
    channels: HashMap<Uuid, Channel>,
    programs: HashMap<Uuid, Program>,
}

impl TimerView {
    pub fn visible(&self, _: &str) -> bool {
        true
    }
}

#[serialize_extension(view = TimerView, model = Timer, rename_all = "PascalCase", clone)]
impl TimerResource {
    #[append]
    fn server_id(&self, view: &TimerView) -> String {
        view.server_id.clone()
    }

    #[append(rename = "Type")]
    fn kind(&self) -> &'static str {
        "Timer"
    }

    #[append]
    fn channel_name(&self, view: &TimerView) -> String {
        view.channels.get(&self.channel_id).map(|c| c.name.clone()).unwrap_or_default()
    }

    #[append]
    fn channel_primary_image_tag(&self, view: &TimerView) -> Option<String> {
        view.channels.get(&self.channel_id)?.logo.as_deref().map(logo_tag)
    }

    #[append]
    fn program_info(&self, view: &TimerView) -> Option<ProgramResource> {
        view.programs.get(&self.program_id?).cloned().map(ProgramResource)
    }

    #[append]
    fn overview(&self, view: &TimerView) -> Option<String> {
        view.programs.get(&self.program_id?)?.overview.clone()
    }

    #[append(rename = "StartDate")]
    fn start_text(&self) -> String {
        ticks_text(&self.start_date)
    }

    #[append(rename = "EndDate")]
    fn end_text(&self) -> String {
        ticks_text(&self.end_date)
    }

    #[append]
    fn run_time_ticks(&self) -> i64 {
        (self.end_date.as_second() - self.start_date.as_second()) * 10_000_000
    }

    #[append]
    fn is_pre_padding_required(&self) -> bool {
        false
    }

    #[append]
    fn is_post_padding_required(&self) -> bool {
        false
    }

    #[append]
    fn service_name(&self) -> &'static str {
        "Emby"
    }

    #[append]
    fn external_id(&self) -> String {
        self.id.simple().to_string()
    }

    #[append]
    fn external_channel_id(&self) -> String {
        self.channel_id.simple().to_string()
    }

    #[append(when)]
    fn external_program_id(&self) -> Option<String> {
        self.program_id.map(|id| id.simple().to_string())
    }

    #[append(when)]
    fn external_series_timer_id(&self) -> Option<String> {
        self.series_timer_id.map(|id| id.simple().to_string())
    }
}

/// The timers' channels and programmes, loaded in one query each, and the programmes' timers that `ProgramView` shows.
async fn timer_view(timers: &[Timer], server_id: &str) -> laravel::Result<(TimerView, ProgramView)> {
    let channel_ids: Vec<Uuid> = timers.iter().map(|t| t.channel_id).collect();
    let program_ids: Vec<Uuid> = timers.iter().filter_map(|t| t.program_id).collect();
    let channels: HashMap<Uuid, Channel> = Channel::query().filter(Channel::id.is_in(channel_ids)).get().await?.into_iter().map(|c| (c.id, c)).collect();
    let programs: HashMap<Uuid, Program> = Program::query().filter(Program::id.is_in(program_ids)).get().await?.into_iter().map(|p| (p.id, p)).collect();
    let names = channels.values().map(|c| (c.id, c.name.clone())).collect();
    let mut program_view = ProgramView { server_id: server_id.to_owned(), channel_names: Some(names), ..Default::default() };
    for t in timers {
        if let Some(p) = t.program_id.and_then(|id| programs.get(&id)) {
            let status = Some(t.status.clone()).filter(|s| s != "Cancelled" && s != "Error");
            program_view.timers.insert(p.id, (Some(t.id.simple().to_string()), t.series_timer_id.map(|s| s.simple().to_string()), status));
        }
    }
    Ok((TimerView { server_id: server_id.to_owned(), channels, programs }, program_view))
}

/// What a series timer response knows beyond the rule: the server.
#[derive(Default)]
pub struct SeriesTimerView {
    server_id: String,
    channels: HashMap<Uuid, String>,
}

impl SeriesTimerView {
    pub fn visible(&self, _: &str) -> bool {
        true
    }
}

#[serialize_extension(view = SeriesTimerView, model = SeriesTimer, rename_all = "PascalCase", clone)]
impl SeriesTimerResource {
    #[append]
    fn server_id(&self, view: &SeriesTimerView) -> String {
        view.server_id.clone()
    }

    #[append(rename = "Type")]
    fn kind(&self) -> &'static str {
        "SeriesTimer"
    }

    #[append]
    fn service_name(&self) -> &'static str {
        "Emby"
    }

    #[append]
    fn is_pre_padding_required(&self) -> bool {
        false
    }

    #[append]
    fn is_post_padding_required(&self) -> bool {
        false
    }

    #[append(rename = "Days")]
    fn day_names(&self) -> Vec<String> {
        self.days.to_vec()
    }

    #[append]
    fn day_pattern(&self) -> Option<&'static str> {
        day_pattern(&self.days)
    }

    #[append(null, rename = "StartDate")]
    fn start_text(&self) -> Option<String> {
        self.start_date.map(|d| ticks_text(&d))
    }

    #[append(when, rename = "EndDate")]
    fn end_text(&self) -> Option<String> {
        self.end_date.map(|d| ticks_text(&d))
    }

    #[append(when)]
    fn channel_name(&self, view: &SeriesTimerView) -> Option<String> {
        view.channels.get(&self.channel_id?).cloned()
    }

    #[append(when, rename = "ProgramId")]
    fn program_simple_id(&self) -> Option<String> {
        self.program_id.map(|id| id.simple().to_string())
    }

    #[append]
    fn external_id(&self) -> String {
        self.id.simple().to_string()
    }

    #[append]
    fn external_channel_id(&self) -> String {
        self.channel_id.unwrap_or(Uuid::nil()).simple().to_string()
    }

    #[append]
    fn image_tags(&self) -> HashMap<&'static str, String> {
        HashMap::new()
    }
}

/// `GET /live_tv/timers`: the timers by start, filtered by channel, series, and whether they are active or scheduled.
pub async fn timers(Authenticated(me): Authenticated<User>, Query(q): Query<TimerQuery>) -> laravel::Result<Scoped<(ProgramView, TimerView), Page<TimerResource>>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    // Jellyfin deletes a cancelled timer, but keeps one its series would book again.
    let mut base = Timer::query().filter(Timer::status.ne("Completed") & (Timer::status.ne("Cancelled") | Timer::series_timer_id.is_not_null()));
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

/// `GET /live_tv/timers/defaults?programId=`: Jellyfin's series defaults (every day, new episodes only, the padding of the options),
/// and with a programme, its name, times and channel, and the rule for it.
pub async fn timer_defaults(Authenticated(me): Authenticated<User>, Query(q): Query<DefaultsQuery>) -> laravel::Result<UseApi<Scoped<SeriesTimerForm, SeriesTimerInputResource>, Json<SeriesTimerInputJson<'static>>>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let mut form = SeriesTimerInput::defaults(&Options::load().await?);
    let program = match q.program_id.filter(|id| !id.is_empty()) {
        Some(id) => Some(Program::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?),
        None => None,
    };
    if let Some(program) = &program {
        form.channel_id = Some(program.channel_id.simple().to_string());
        form.name = program.title.clone();
        form.start_date = Some(ticks_text(&program.start_date));
        form.record_new_only = !program.is_repeat;
        form.skip_episodes_in_library = !program.is_repeat;
        form.program_id = Some(program.id.simple().to_string());
    }
    let channel_name = match &program {
        Some(p) => Channel::find(p.channel_id).await?.map(|c| c.name),
        None => None,
    };
    Ok(Scoped(SeriesTimerForm { server_id: server_id().to_owned(), program, channel_name }, SeriesTimerInputResource(form)).into())
}

/// `GET /live_tv/timers/{id}`
pub async fn timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Scoped<(ProgramView, TimerView), Option<TimerResource>>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    // Jellyfin answers an unknown timer with a 200 and a null body.
    let timer = match resources::parse_id(&id) {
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
    let mut timer = Timer::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    // DefaultLiveTvService.UpdateTimerAsync: only the paddings change, and not while recording.
    if timer.status != "InProgress" {
        update!(timer { pre_padding_seconds: info.pre_padding_seconds, post_padding_seconds: info.post_padding_seconds }).await?;
    }
    Ok(NoContent)
}

/// `DELETE /live_tv/timers/{id}`: the timer is cancelled, and a recording of it in progress is stopped.
pub async fn cancel_timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::live_tv_management, ()).await?;
    let mut timer = Timer::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    recorder::stop(timer.id).await?;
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

/// The series timers' channel names.
async fn series_view(series: &[SeriesTimer], server_id: &str) -> laravel::Result<SeriesTimerView> {
    let ids: Vec<Uuid> = series.iter().filter_map(|s| s.channel_id).collect();
    let channels = Channel::query().filter(Channel::id.is_in(ids)).get().await?.into_iter().map(|c| (c.id, c.name)).collect();
    Ok(SeriesTimerView { server_id: server_id.to_owned(), channels })
}

/// `POST /live_tv/series_timers`: books the timers of the programmes to come with its title.
pub async fn store_series_timer(Authenticated(me): Authenticated<User>, Valid(info): Valid<SeriesTimerInput>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::live_tv_management, ()).await?;
    let program_id = info.program_id.as_deref().and_then(resources::parse_id);
    let channel_id = info.channel_id.as_deref().and_then(resources::parse_id);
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
    let series = SeriesTimer::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let view = series_view(std::slice::from_ref(&series), server_id()).await?;
    Ok(Scoped(view, SeriesTimerResource(series)))
}

/// `POST /live_tv/series_timers/{id}`: the rule is changed, then its timers are booked again for the programmes to come.
pub async fn update_series_timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>, Valid(info): Valid<SeriesTimerInput>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::live_tv_management, ()).await?;
    let mut series = SeriesTimer::find(resources::parse_id(&id).or_abort(404)?).await?.or_abort(404)?;
    let channel_id = info.channel_id.as_deref().and_then(resources::parse_id);
    let start_date = info.start_date.as_deref().map(time).transpose()?;
    let end_date = info.end_date.as_deref().map(time).transpose()?;
    update!(series { channel_id, name: info.name, record_any_channel: info.record_any_channel, record_any_time: info.record_any_time, record_new_only: info.record_new_only, skip_episodes_in_library: info.skip_episodes_in_library, days: db::Json(info.days), pre_padding_seconds: info.pre_padding_seconds, post_padding_seconds: info.post_padding_seconds, keep_up_to: info.keep_up_to, keep_until: info.keep_until, priority: info.priority, start_date, end_date }).await?;
    series.schedule().await?;
    Ok(NoContent)
}

/// `DELETE /live_tv/series_timers/{id}`: its timers still to come are cancelled; its recordings stay.
pub async fn cancel_series_timer(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::live_tv_management, ()).await?;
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
    Ok(NoContent)
}

const RECORDED_KINDS: [&str; 3] = ["Movie", "Episode", "Video"];

/// The recordings libraries the user may open.
async fn recorded_libraries(user: &User) -> laravel::Result<Vec<Uuid>> {
    let libraries = Options::load().await?.ensure_libraries().await?;
    Ok(libraries.iter().filter(|l| items::library_allowed(user, Some(l.id))).map(|l| l.id).collect())
}

/// What Jellyfin's `AddInfoToRecordingDto` adds to an item whose file a recording is still writing.
#[derive(Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Live {
    #[serde(skip_serializing_if = "Option::is_none")]
    series_timer_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    timer_id: Option<String>,
    start_date: String,
    end_date: String,
    status: String,
    is_repeat: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    episode_title: Option<String>,
    is_movie: bool,
    is_series: bool,
    is_sports: bool,
    is_live: bool,
    is_news: bool,
    is_kids: bool,
    is_premiere: bool,
    /// Jellyfin divides the elapsed ticks by the end's in integers: always 0.
    completion_percentage: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    channel_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    channel_primary_image_tag: Option<String>,
}

/// The items among `items` whose file a recording is still writing, as `ItemView::live` keeps them.
pub async fn active(files: &[(Uuid, String)]) -> laravel::Result<HashMap<Uuid, Live>> {
    let mut live = HashMap::new();
    for recording in Recording::query().filter(Recording::status.eq("InProgress")).get().await? {
        if let Some((id, _)) = files.iter().find(|(_, path)| *path == recording.path) {
            live.insert(*id, shown(&recording).await?);
        }
    }
    Ok(live)
}

/// The recording's timer, programme and channel, as Jellyfin reads them from its active recording's timer.
async fn shown(recording: &Recording) -> laravel::Result<Live> {
    let timer = match recording.timer_id {
        Some(id) => Timer::find(id).await?,
        None => None,
    };
    let program = match timer.as_ref().and_then(|t| t.program_id) {
        Some(id) => Program::find(id).await?,
        None => None,
    };
    let channel = match recording.channel_id {
        Some(id) => Channel::find(id).await?,
        None => None,
    };
    let p = program.as_ref();
    let flag = |f: fn(&Program) -> bool| p.is_some_and(f);
    Ok(Live {
        series_timer_id: recording.series_timer_id.map(|id| id.simple().to_string()),
        timer_id: recording.timer_id.map(|id| id.simple().to_string()),
        start_date: ticks_text(timer.as_ref().map_or(&recording.start_date, |t| &t.start_date)),
        end_date: ticks_text(timer.as_ref().map_or(&recording.end_date, |t| &t.end_date)),
        status: recording.status.clone(),
        is_repeat: flag(|p| p.is_repeat),
        episode_title: recording.episode_title.clone(),
        is_movie: flag(|p| p.is_movie),
        is_series: p.map_or(recording.series_timer_id.is_some(), |p| p.is_series),
        is_sports: flag(|p| p.is_sports),
        is_live: flag(|p| p.is_live),
        is_news: flag(|p| p.is_news),
        is_kids: flag(|p| p.is_kids),
        is_premiere: flag(|p| p.is_premiere),
        completion_percentage: 0,
        channel_primary_image_tag: channel.as_ref().and_then(|c| c.logo.as_deref()).map(logo_tag),
        channel_name: channel.map(|c| c.name),
    })
}

/// `GET /live_tv/recordings`: as Jellyfin's `GetEmbyRecordingsAsync`, the videos of the recordings libraries, newest first.
pub async fn recordings(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(q): Query<RecordingQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    user.authorize(AdminPolicy::live_tv_access, ()).await?;
    let libraries = recorded_libraries(&user).await?;
    let mut base = Item::query().filter(Item::library_id.is_in(libraries.clone()) & Item::kind.is_in(RECORDED_KINDS));
    let mut engine = vec![Item::library_id.is_in(libraries), Item::kind.is_in(RECORDED_KINDS)];
    for (asked, kind) in [(q.is_movie, "Movie"), (q.is_series, "Episode")] {
        let condition = match asked {
            Some(true) => Item::kind.eq(kind),
            Some(false) => Item::kind.ne(kind),
            None => continue,
        };
        base = base.filter(condition.clone());
        engine.push(condition);
    }
    // Jellyfin gathers the genres of both flags into one list: a recording with any of them matches.
    let genres: Vec<&str> = [(q.is_sports, &["Sports"][..]), (q.is_kids, &["Kids", "Children", "Family"][..])].into_iter().filter(|(asked, _)| *asked).flat_map(|(_, g)| g.iter().copied()).collect();
    if !genres.is_empty() {
        base = base.filter(Item::genres.exists_where(Genre::name.is_in(genres.clone())));
        engine.push(db::col("genres").is_in(genres));
    }
    // The path of a recording in progress has no twin in the engine: that listing stays in SQL.
    if q.is_in_progress {
        base = base.filter(Item::path.is_in(Recording::query().filter(Recording::status.eq("InProgress")).select_column(Recording::path)));
    }
    let start_index = q.start_index;
    let limit = q.limit.unwrap_or(u64::MAX);
    let engine_keys = if q.is_in_progress { None } else { items::keys_without_playlists(&user, engine, vec![db::col("created_micros").desc()], start_index, limit).await? };
    let (mut found, total_record_count) = match engine_keys {
        Some((keys, total)) => {
            let total = if shape.total() { total } else { start_index + keys.len() as u64 };
            (items::in_key_order(super::listing::eager(Item::query(), &shape, &user), keys).await?, total)
        }
        None => {
            let counted = base.clone();
            let found = super::listing::eager(base.order_by(Item::created_at.desc()).offset(start_index), &shape, &user);
            let found = match q.limit {
                Some(limit) => found.limit(limit),
                None => found,
            }
            .get()
            .await?;
            let total = super::listing::total_for(&shape, &counted, start_index, q.limit, found.len()).await?;
            (found, total)
        }
    };
    let view = super::listing::view(&mut found, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: found.into_iter().map(ItemResource).collect(), total_record_count, start_index, owner_id: None }))
}

/// `GET /live_tv/recordings/{id}`: a recording is an item; one still being written shows its recording, as every item does.
pub async fn recording(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, request: Request) -> laravel::Result<UseApi<Response, Json<items::Detail>>> {
    let user = choice.user(me).await?;
    user.authorize(AdminPolicy::live_tv_access, ()).await?;
    items::show(Authenticated(user), Query(UserChoice::default()), Params(id), request).await
}

/// `DELETE /live_tv/recordings/{id}`: the item goes, its file stays (Jellyfin's `DeleteFileLocation = false`); a recording still running is stopped first.
pub async fn destroy_recording(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::live_tv_management, ()).await?;
    let id = resources::parse_id(&id).or_abort(404)?;
    // As Jellyfin's GetItemById: any item, not only a recording.
    let item = Item::first_where(Item::id.eq(id)).await?.or_abort(404)?;
    super::deletion::remove(item, false).await?;
    Ok(NoContent)
}

/// `GET /live_tv/recordings/folders`: the recordings libraries the user may open.
pub async fn folders(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>) -> laravel::Result<Json<Page<items::View>>> {
    let rules = crate::models::current_sort_rules().await?;
    let user = choice.user(me).await?;
    user.authorize(AdminPolicy::live_tv_access, ()).await?;
    let mut out = Vec::new();
    for library in Options::load().await?.ensure_libraries().await?.iter().filter(|l| items::library_allowed(&user, Some(l.id))) {
        let children = Item::query().filter(Item::library_id.eq(library.id) & Item::parent_id.is_null() & Item::owner_id.is_null()).count().await?;
        out.push(items::view(library, children as i64, server_id(), &rules));
    }
    Ok(Json(Page { total_record_count: out.len() as u64, items: out, start_index: 0, owner_id: None }))
}

/// `GET /live_tv/recordings/groups` and `/series`: obsolete in Jellyfin, always empty.
pub async fn groups(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Page<MinimalItem>>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    Ok(Json(Page { items: Vec::new(), total_record_count: 0, start_index: 0, owner_id: None }))
}

/// `GET /live_tv/recordings/groups/{id}`: obsolete in Jellyfin, always 404.
pub async fn group(Authenticated(me): Authenticated<User>, Params(_): Params<String>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    None::<NoContent>.or_abort(404)
}

/// `GET /live_tv/live_recordings/{id}/stream`: the file of the timer's recording as it is so far, as MPEG-TS.
pub async fn stream(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<UseApi<Response, media::Video>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let timer_id = resources::parse_id(&id).or_abort(404)?;
    let recording = Recording::first_where(Recording::timer_id.eq(timer_id) & Recording::status.eq("InProgress")).await?.or_abort(404)?;
    Ok(storage::disk("media")?.response(&recording.path)?.content_type("video/mp2t").into_response().into())
}
