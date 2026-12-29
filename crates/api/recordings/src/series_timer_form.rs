//! The series timer as Jellyfin's form shows it: the defaults of a new rule, and the response that carries them.

use std::collections::HashMap;

use laravel::prelude::*;
use laravel::str::Uuid;
use serde::Serialize;

use larafin_db::{AdminPolicy, Channel, Program, User};
use larafin_item_resources::ticks_text;
use larafin_json::Json;
use larafin_live_tv::Options;
use larafin_macros::serialize_extension;
use larafin_openapi::UseApi;
use larafin_scoped::{Scope, Scoped};
use larafin_settings::server_id;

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
pub(crate) fn day_pattern(days: &[String]) -> Option<&'static str> {
    let exactly = |set: &[&str]| days.len() == set.len() && set.iter().all(|d| days.iter().any(|x| x == d));
    [("Daily", &ALL_DAYS[..]), ("Weekdays", &["Monday", "Tuesday", "Wednesday", "Thursday", "Friday"][..]), ("Weekends", &["Saturday", "Sunday"][..])]
        .into_iter()
        .find(|(_, set)| exactly(set))
        .map(|(pattern, _)| pattern)
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DefaultsQuery {
    program_id: Option<String>,
}

/// `GET /live_tv/timers/defaults?programId=`: Jellyfin's series defaults (every day, new episodes only, the padding of the options),
/// and with a programme, its name, times and channel, and the rule for it.
pub async fn timer_defaults(Authenticated(me): Authenticated<User>, Query(q): Query<DefaultsQuery>) -> laravel::Result<UseApi<Scoped<SeriesTimerForm, SeriesTimerInputResource>, Json<SeriesTimerInputJson<'static>>>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let mut form = SeriesTimerInput::defaults(&Options::load().await?);
    let program = match q.program_id.filter(|id| !id.is_empty()) {
        Some(id) => Some(Program::find(larafin_ids::parse_id(&id).or_abort(404)?).await?.or_abort(404)?),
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
