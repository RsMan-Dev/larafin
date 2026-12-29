//! Scheduled tasks: Jellyfin's list. The library scan, trickplay and the guide queue their own jobs; every other task
//! runs as one `RunTask` job (see `task_work`), which keeps its progress and outcome.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use laravel::config::Section;
use laravel::db::{self, col};
use laravel::http::NoContent;
use laravel::prelude::*;
use larafin_json::Json;
use laravel::stream::{StreamExt, TryStreamExt};
use serde::{Deserialize, Serialize};

use super::dashboard::{save, section};
use crate::config::server::Server;
use crate::extensions::{self, Extension, TaskSpec};
use crate::jellyfin::defaults;
use crate::jellyfin::resources;
use crate::jellyfin::strings;
use crate::jobs::task_work::{self, Outcome};
use crate::jobs::{GenerateTrickplay, RefreshGuide, RunTask, scan_library};
use crate::models::{Item, Library, TunerHost, User};
use crate::policies::AdminPolicy;

const TICKS_PER_SECOND: i64 = 10_000_000;
const HOUR: i64 = 36_000_000_000;
static STARTED: AtomicBool = AtomicBool::new(false);

/// One of Jellyfin's tasks; `job` names the queued job larafin runs for it.
struct Spec {
    id: &'static str,
    name: &'static str,
    key: &'static str,
    job: &'static str,
    category: &'static str,
    triggers: &'static [Trigger],
}

const fn spec(id: &'static str, name: &'static str, key: &'static str, job: &'static str, category: &'static str, triggers: &'static [Trigger]) -> Spec {
    Spec { id, name, key, job, category, triggers }
}

const LIBRARY: &str = "TasksLibraryCategory";
const MAINTENANCE: &str = "TasksMaintenanceCategory";
const DAY: &[Trigger] = &[Trigger::IntervalTrigger { interval_ticks: 24 * HOUR, max_runtime_ticks: None }];
const STARTUP_AND_DAY: &[Trigger] = &[Trigger::StartupTrigger { max_runtime_ticks: None }, Trigger::IntervalTrigger { interval_ticks: 24 * HOUR, max_runtime_ticks: None }];

/// Jellyfin's tasks, in its order; the description key is the name key followed by `Description`.
const TASKS: [Spec; 20] = [
    spec("AudioNormalization", "TaskAudioNormalization", "AudioNormalization", "RunTask", LIBRARY, DAY),
    spec("RefreshChapterImages", "TaskRefreshChapterImages", "RefreshChapterImages", "RunTask", LIBRARY, &[Trigger::DailyTrigger { time_of_day_ticks: 2 * HOUR, max_runtime_ticks: Some(4 * HOUR) }]),
    spec("CleanActivityLog", "TaskCleanActivityLog", "CleanActivityLog", "RunTask", MAINTENANCE, &[]),
    spec("CleanupUserDataTask", "CleanupUserDataTask", "CleanupUserDataTask", "RunTask", MAINTENANCE, &[]),
    spec("DeleteCacheFiles", "TaskCleanCache", "DeleteCacheFiles", "RunTask", MAINTENANCE, DAY),
    spec("CleanLogFiles", "TaskCleanLogs", "CleanLogFiles", "RunTask", MAINTENANCE, DAY),
    spec("DeleteTranscodeFiles", "TaskCleanTranscode", "DeleteTranscodeFiles", "RunTask", MAINTENANCE, STARTUP_AND_DAY),
    spec("TaskExtractMediaSegments", "TaskExtractMediaSegments", "TaskExtractMediaSegments", "RunTask", LIBRARY, &[Trigger::IntervalTrigger { interval_ticks: 12 * HOUR, max_runtime_ticks: None }]),
    spec("OptimizeDatabaseTask", "TaskOptimizeDatabase", "OptimizeDatabaseTask", "RunTask", MAINTENANCE, &[Trigger::IntervalTrigger { interval_ticks: 6 * HOUR, max_runtime_ticks: None }]),
    spec("RefreshPeople", "TaskRefreshPeople", "RefreshPeople", "RunTask", LIBRARY, &[Trigger::IntervalTrigger { interval_ticks: 168 * HOUR, max_runtime_ticks: None }]),
    spec("PluginUpdates", "TaskUpdatePlugins", "PluginUpdates", "RunTask", "TasksApplicationCategory", STARTUP_AND_DAY),
    spec("scan", "TaskRefreshLibrary", "RefreshLibrary", "ScanLibrary", LIBRARY, &[Trigger::IntervalTrigger { interval_ticks: 12 * HOUR, max_runtime_ticks: None }]),
    spec("KeyframeExtraction", "TaskKeyframeExtractor", "KeyframeExtraction", "RunTask", LIBRARY, &[]),
    spec("guide", "TaskRefreshGuide", "RefreshGuide", "RefreshGuide", "TasksLiveTvCategory", DAY),
    spec("RefreshInternetChannels", "TaskRefreshChannels", "RefreshInternetChannels", "RunTask", "TasksChannelsCategory", DAY),
    spec("DownloadLyrics", "TaskDownloadMissingLyrics", "DownloadLyrics", "RunTask", LIBRARY, DAY),
    spec("TmdbRefreshUpcomingEpisodes", "TaskTmdbRefreshUpcomingEpisodes", "TmdbRefreshUpcomingEpisodes", "RunTask", LIBRARY, &[Trigger::IntervalTrigger { interval_ticks: 168 * HOUR, max_runtime_ticks: None }]),
    spec("trickplay", "TaskRefreshTrickplayImages", "RefreshTrickplayImages", "GenerateTrickplay", LIBRARY, &[Trigger::DailyTrigger { time_of_day_ticks: 3 * HOUR, max_runtime_ticks: None }]),
    spec("MoveTrickplayImages", "TaskMoveTrickplayImages", "MoveTrickplayImages", "RunTask", MAINTENANCE, &[]),
    spec("DownloadSubtitles", "TaskDownloadMissingSubtitles", "DownloadSubtitles", "RunTask", LIBRARY, DAY),
];

/// Each task's .NET type, by key: Jellyfin's task id is `GetMD5` of its full name.
const TYPES: [(&str, &str); 20] = [
    ("AudioNormalization", "Emby.Server.Implementations.ScheduledTasks.Tasks.AudioNormalizationTask"),
    ("RefreshChapterImages", "Emby.Server.Implementations.ScheduledTasks.Tasks.ChapterImagesTask"),
    ("CleanActivityLog", "Emby.Server.Implementations.ScheduledTasks.Tasks.CleanActivityLogTask"),
    ("CleanupUserDataTask", "Emby.Server.Implementations.ScheduledTasks.Tasks.CleanupUserDataTask"),
    ("DeleteCacheFiles", "Emby.Server.Implementations.ScheduledTasks.Tasks.DeleteCacheFileTask"),
    ("CleanLogFiles", "Emby.Server.Implementations.ScheduledTasks.Tasks.DeleteLogFileTask"),
    ("DeleteTranscodeFiles", "Emby.Server.Implementations.ScheduledTasks.Tasks.DeleteTranscodeFileTask"),
    ("TaskExtractMediaSegments", "Emby.Server.Implementations.ScheduledTasks.Tasks.MediaSegmentExtractionTask"),
    ("OptimizeDatabaseTask", "Emby.Server.Implementations.ScheduledTasks.Tasks.OptimizeDatabaseTask"),
    ("RefreshPeople", "Emby.Server.Implementations.ScheduledTasks.Tasks.PeopleValidationTask"),
    ("PluginUpdates", "Emby.Server.Implementations.ScheduledTasks.Tasks.PluginUpdateTask"),
    ("RefreshLibrary", "Emby.Server.Implementations.ScheduledTasks.Tasks.RefreshMediaLibraryTask"),
    ("KeyframeExtraction", "Jellyfin.MediaEncoding.Hls.ScheduledTasks.KeyframeExtractionScheduledTask"),
    ("RefreshGuide", "Jellyfin.LiveTv.Guide.RefreshGuideScheduledTask"),
    ("RefreshInternetChannels", "Jellyfin.LiveTv.Channels.RefreshChannelsScheduledTask"),
    ("DownloadLyrics", "MediaBrowser.Providers.Lyric.LyricScheduledTask"),
    ("TmdbRefreshUpcomingEpisodes", "MediaBrowser.Providers.Plugins.Tmdb.TV.TmdbUpcomingEpisodesTask"),
    ("RefreshTrickplayImages", "MediaBrowser.Providers.Trickplay.TrickplayImagesTask"),
    ("MoveTrickplayImages", "MediaBrowser.Providers.Trickplay.TrickplayMoveImagesTask"),
    ("DownloadSubtitles", "MediaBrowser.Providers.MediaInfo.SubtitleScheduledTask"),
];

/// The id clients see, Jellyfin's.
fn public_id(key: &str) -> String {
    let kind = TYPES.iter().find(|(k, _)| *k == key).map_or(key, |(_, t)| *t);
    crate::jellyfin::name_id::guid(kind).simple().to_string()
}

/// A task by Jellyfin's id or larafin's own, which keys its stored state and jobs.
fn describe(id: &str) -> laravel::Result<&'static Spec> {
    TASKS.iter().find(|t| t.id == id || public_id(t.key) == id.to_ascii_lowercase().replace('-', "")).or_abort(404)
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ScheduledTask {
    name: String,
    state: &'static str,
    id: String,
    key: String,
    category: String,
    description: String,
    is_hidden: bool,
    triggers: Shown,
    #[serde(skip_serializing_if = "Option::is_none")]
    current_progress_percentage: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_execution_result: Option<LastResult>,
}

/// The last run: a `RunTask` task's own outcome; for the tasks that queue jobs, the last start, as both times.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct LastResult {
    #[serde(flatten)]
    outcome: Outcome,
    name: String,
    key: String,
    id: String,
}

/// Jellyfin's TaskTriggerInfo, built in or saved by the admin; an unknown `Type` or day is refused.
#[derive(Serialize, Deserialize, Clone, schemars::JsonSchema)]
#[serde(tag = "Type", rename_all_fields = "PascalCase")]
pub enum Trigger {
    IntervalTrigger {
        #[serde(default)]
        interval_ticks: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_runtime_ticks: Option<i64>,
    },
    DailyTrigger {
        #[serde(default)]
        time_of_day_ticks: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_runtime_ticks: Option<i64>,
    },
    WeeklyTrigger {
        #[serde(default)]
        time_of_day_ticks: i64,
        day_of_week: DayOfWeek,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_runtime_ticks: Option<i64>,
    },
    StartupTrigger {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_runtime_ticks: Option<i64>,
    },
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, schemars::JsonSchema, laravel::Enum)]
pub enum DayOfWeek {
    Sunday,
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
}

/// A trigger as the dashboard sends it (`POST /ScheduledTasks/{id}/Triggers`), flat as Jellyfin's TaskTriggerInfo.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct TriggerInput {
    #[serde(rename = "Type")]
    kind: TriggerKind,
    #[schemars(extend("default" = 0))]
    interval_ticks: Option<i64>,
    #[schemars(extend("default" = 0))]
    time_of_day_ticks: Option<i64>,
    day_of_week: Option<DayOfWeek>,
    max_runtime_ticks: Option<i64>,
}

#[derive(Serialize, Deserialize, schemars::JsonSchema, laravel::Enum)]
pub enum TriggerKind {
    IntervalTrigger,
    DailyTrigger,
    WeeklyTrigger,
    StartupTrigger,
}

impl TryFrom<TriggerInput> for Trigger {
    type Error = laravel::Error;

    /// A weekly trigger without its day is refused, as the tagged form refused it.
    fn try_from(t: TriggerInput) -> laravel::Result<Self> {
        let max_runtime_ticks = t.max_runtime_ticks;
        Ok(match t.kind {
            TriggerKind::IntervalTrigger => Self::IntervalTrigger { interval_ticks: t.interval_ticks.unwrap_or(0), max_runtime_ticks },
            TriggerKind::DailyTrigger => Self::DailyTrigger { time_of_day_ticks: t.time_of_day_ticks.unwrap_or(0), max_runtime_ticks },
            TriggerKind::WeeklyTrigger => Self::WeeklyTrigger { time_of_day_ticks: t.time_of_day_ticks.unwrap_or(0), day_of_week: t.day_of_week.or_abort(400)?, max_runtime_ticks },
            TriggerKind::StartupTrigger => Self::StartupTrigger { max_runtime_ticks },
        })
    }
}

/// The `tasks` section: when each task last ran, and the triggers the admin saved for it.
#[derive(Serialize, Deserialize, Default, schemars::JsonSchema)]
struct TaskState {
    #[serde(default)]
    last_run: BTreeMap<String, i64>,
    /// When a task on an interval that never ran starts first.
    #[serde(default)]
    first_run: BTreeMap<String, i64>,
    #[serde(default)]
    triggers: BTreeMap<String, Vec<Trigger>>,
}

async fn load_state(server: &Server) -> laravel::Result<TaskState> {
    Ok(serde_json::from_value(section("tasks", server).await?)?)
}

async fn save_state(state: &TaskState) -> laravel::Result<()> {
    save("tasks", &serde_json::to_value(state)?).await
}

/// Jellyfin's triggers until the admin saves a list for the task; a saved empty list stays empty.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(untagged)]
enum Shown {
    Saved(Vec<Trigger>),
    Default(&'static [Trigger]),
}

/// The payloads of the queued jobs, read once per request: a task is `Running` when its job appears in one.
#[laravel::once]
async fn queued_payloads() -> laravel::Result<Vec<String>> {
    db::table("jobs").pluck("payload").await
}

/// Whether a payload is one of the task's jobs; `RunTask` payloads also carry the task id.
fn of_task(payload: &str, id: &str, job: &str) -> bool {
    payload.contains(job) && (job != "RunTask" || payload.contains(&format!("\"{id}\"")))
}

/// `Running` while the task's jobs wait in the queue or its `RunTask` works; `Cancelling` once stopped meanwhile.
async fn task(id: &str, stored: &TaskState, server: &Server) -> laravel::Result<ScheduledTask> {
    let &Spec { id, name, key, job, category, triggers } = describe(id)?;
    let description = match name {
        "TaskCleanLogs" => strings::server("TaskCleanLogsDescription", &[&section("system", server).await?["LogFileRetentionDays"].to_string()]).await?,
        _ => strings::server(&format!("{name}Description"), &[]).await?,
    };
    let (name, category) = (strings::server(name, &[]).await?, strings::server(category, &[]).await?);
    let progress: Option<f64> = laravel::cache::get(&task_work::progress_key(id)).await?;
    let queued = progress.is_some() || queued_payloads().await?.iter().any(|payload| of_task(payload, id, job));
    let state = match queued {
        false => "Idle",
        true if laravel::cache::get::<bool>(&task_work::cancel_key(id)).await?.is_some() => "Cancelling",
        true => "Running",
    };
    // Jellyfin hides the guide without a tuner and the channels without a channel plugin, which larafin never has.
    let is_hidden = match id {
        "guide" => TunerHost::query().count().await? == 0,
        "RefreshInternetChannels" => true,
        _ => false,
    };
    let triggers = match stored.triggers.get(id).cloned() {
        Some(list) => Shown::Saved(list),
        None => Shown::Default(triggers),
    };
    let outcome = match job {
        "RunTask" => laravel::cache::get::<Outcome>(&task_work::outcome_key(id)).await?,
        _ => completed(stored.last_run.get(id).copied()),
    };
    let last_execution_result = outcome.map(|outcome| LastResult { outcome, name: name.clone(), key: key.to_owned(), id: public_id(key) });
    let current_progress_percentage = progress.filter(|_| queued);
    Ok(ScheduledTask { name, state, id: public_id(key), key: key.to_owned(), category, description, is_hidden, triggers, current_progress_percentage, last_execution_result })
}

/// The last start of a task that queues jobs (or an extension's last run), shown as both its times.
fn completed(last: Option<i64>) -> Option<Outcome> {
    last.and_then(|s| laravel::time::Timestamp::from_second(s).ok()).map(|at| Outcome {
        start_time_utc: at.to_string(),
        end_time_utc: at.to_string(),
        status: "Completed".to_owned(),
        error_message: None,
    })
}

/// An extension's task as the list shows it: its key is `extension:<id>:<name>`, its category the extension's name.
fn extension_key(extension: &str, name: &str) -> String {
    format!("extension:{extension}:{name}")
}

/// The enabled extensions' tasks, in the order of their manifests.
fn extension_tasks() -> Vec<(Arc<Extension>, TaskSpec)> {
    let mut tasks = Vec::new();
    for extension in extensions::with_hook("tasks") {
        for spec in extension.manifest.tasks.clone() {
            tasks.push((extension.clone(), spec));
        }
    }
    tasks
}

fn find_extension_task(id: &str) -> Option<(Arc<Extension>, TaskSpec)> {
    let id = id.to_ascii_lowercase().replace('-', "");
    extension_tasks().into_iter().find(|(e, t)| public_id(&extension_key(&e.manifest.id, &t.name)) == id)
}

/// The name and category come from the extension's texts in the request's language, else from its manifest.
async fn extension_info(extension: &Extension, spec: &TaskSpec) -> laravel::Result<ScheduledTask> {
    let culture = resources::server_culture().await?;
    let texts = extension.strings.get(culture.split('-').next().unwrap_or("en"));
    let text = |path: &str| texts.and_then(|t| t.pointer(path)).and_then(|v| v.as_str()).map(str::to_owned);
    let name = text(&format!("/manifest/tasks/{}", spec.name)).unwrap_or_else(|| if spec.title.is_empty() { spec.name.clone() } else { spec.title.clone() });
    let category = text("/manifest/name").unwrap_or_else(|| extension.manifest.name.clone());
    let key = extension_key(&extension.manifest.id, &spec.name);
    let progress: Option<f64> = laravel::cache::get(&task_work::progress_key(&key)).await?;
    let queued = extensions::running(&key);
    let triggers = match spec.hours {
        0 => Vec::new(),
        hours => vec![Trigger::IntervalTrigger { interval_ticks: i64::from(hours) * HOUR, max_runtime_ticks: None }],
    };
    let last = extensions::value(&extension.manifest.id, &format!(":ran:{}", spec.name)).await?.and_then(|b| String::from_utf8(b).ok()?.parse::<i64>().ok());
    let outcome = completed(last);
    let last_execution_result = outcome.map(|outcome| LastResult { outcome, name: name.clone(), key: key.clone(), id: public_id(&key) });
    Ok(ScheduledTask {
        name,
        state: if queued { "Running" } else { "Idle" },
        id: public_id(&key),
        key,
        category,
        description: String::new(),
        is_hidden: false,
        triggers: Shown::Saved(triggers),
        current_progress_percentage: progress.filter(|_| queued),
        last_execution_result,
    })
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Filter {
    is_hidden: Option<bool>,
    #[serde(default = "defaults::yes")]
    is_enabled: bool,
}

/// `GET /ScheduledTasks`
pub async fn index(Authenticated(me): Authenticated<User>, Query(filter): Query<Filter>, server: Section<Server>) -> laravel::Result<Json<Vec<ScheduledTask>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let stored = load_state(&server).await?;
    let mut tasks = laravel::stream::iter(TASKS.map(|spec| task(spec.id, &stored, &server))).buffered(TASKS.len()).try_collect::<Vec<_>>().await?;
    for (extension, spec) in extension_tasks() {
        tasks.push(extension_info(&extension, &spec).await?);
    }
    // Every task is enabled, as in Jellyfin.
    let list = tasks.into_iter().filter(|task| filter.is_hidden.is_none_or(|h| h == task.is_hidden) && filter.is_enabled).collect();
    Ok(Json(list))
}

/// `GET /ScheduledTasks/{id}`
pub async fn show(Authenticated(me): Authenticated<User>, Params(id): Params<String>, server: Section<Server>) -> laravel::Result<Json<ScheduledTask>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    if let Some((extension, spec)) = find_extension_task(&id) {
        return Ok(Json(extension_info(&extension, &spec).await?));
    }
    Ok(Json(task(&id, &load_state(&server).await?, &server).await?))
}

/// `POST /ScheduledTasks/Running/{id}`
pub async fn run(Authenticated(me): Authenticated<User>, Params(id): Params<String>, server: Section<Server>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    if let Some((extension, spec)) = find_extension_task(&id) {
        laravel::task::spawn(extensions::run_task(extension, spec.name));
        return Ok(NoContent);
    }
    let id = describe(&id)?.id;
    start(id).await?;
    let mut stored = load_state(&server).await?;
    stored.last_run.insert(id.to_owned(), laravel::now().timestamp().as_second());
    save_state(&stored).await?;
    Ok(NoContent)
}

/// Starts the task's jobs; a `RunTask` task already queued or running is left alone, as Jellyfin does.
pub async fn start(id: &str) -> laravel::Result<()> {
    match describe(id)?.id {
        "scan" => {
            for library in Library::query().get().await? {
                scan_library::dispatch_once(library.id).await?;
            }
        }
        "trickplay" => {
            // Jellyfin extracts trickplay only for libraries whose options turn it on.
            let enabled: Vec<_> = Library::query().get().await?.into_iter()
                .filter(|l| l.options.as_ref().is_some_and(|o| o["EnableTrickplayImageExtraction"].as_bool() == Some(true))).map(|l| l.id).collect();
            for item in Item::query().with(Item::media).filter(Item::runtime_seconds.gt(0)).filter(Item::library_id.is_in(enabled)).get().await? {
                if item.media_data().is_some_and(|m| m.trickplay.is_none()) {
                    GenerateTrickplay { item_id: item.id }.dispatch().await?;
                }
            }
        }
        "guide" => {
            RefreshGuide.dispatch().await?;
        }
        id => {
            // A running job stays reserved in the table; a progress left by a worker killed mid-run must not block a new run.
            let payloads: Vec<String> = db::table("jobs").pluck("payload").await?;
            let busy = payloads.iter().any(|p| of_task(p, id, "RunTask"));
            if !busy {
                RunTask { id: id.to_owned() }.dispatch().await?;
            }
        }
    }
    Ok(())
}

/// `DELETE /ScheduledTasks/Running/{id}`: drops the jobs still waiting; a running `RunTask` stops at its next
/// progress report, other started jobs finish.
pub async fn stop(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let &Spec { id, job, .. } = describe(&id)?;
    if job == "RunTask" {
        if laravel::cache::get::<f64>(&task_work::progress_key(id)).await?.is_some() {
            laravel::cache::put(&task_work::cancel_key(id), true, 1.days()).await?;
        }
        db::table("jobs").filter(col("payload").contains(job) & col("payload").contains(format!("\"{id}\""))).delete().await?;
    } else {
        db::table("jobs").filter(col("payload").contains(job)).delete().await?;
    }
    Ok(NoContent)
}

/// `POST /ScheduledTasks/{id}/Triggers` with the whole list.
pub async fn triggers(Authenticated(me): Authenticated<User>, Params(id): Params<String>, server: Section<Server>, Json(sent): Json<Vec<TriggerInput>>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let id = describe(&id)?.id;
    let list = sent.into_iter().map(Trigger::try_from).collect::<laravel::Result<Vec<_>>>()?;
    let mut stored = load_state(&server).await?;
    stored.triggers.insert(id.to_owned(), list);
    save_state(&stored).await?;
    Ok(NoContent)
}

/// Whether a trigger fires at this minute (server local time): startup ones only at boot, intervals from the last run.
pub fn due(trigger: &Trigger, now: &laravel::time::ZonedDateTime, last_run: Option<i64>, boot: bool) -> bool {
    let minute_of_day = i64::from(now.hour()) * 60 + i64::from(now.minute());
    match *trigger {
        Trigger::StartupTrigger { .. } => boot,
        _ if boot => false,
        Trigger::DailyTrigger { time_of_day_ticks, .. } => minute_of_day == time_of_day_ticks / TICKS_PER_SECOND / 60,
        Trigger::WeeklyTrigger { time_of_day_ticks, day_of_week, .. } => {
            minute_of_day == time_of_day_ticks / TICKS_PER_SECOND / 60 && format!("{day_of_week:?}") == format!("{:?}", now.weekday())
        }
        Trigger::IntervalTrigger { interval_ticks, .. } => {
            let every = (interval_ticks / TICKS_PER_SECOND).max(60);
            last_run.is_none_or(|last| now.timestamp().as_second() - last >= every)
        }
    }
}

/// Run every minute by the HTTP server (`src/app.rs`). Nothing starts while someone watches: an interval's task starts after.
pub async fn run_due() -> laravel::Result<()> {
    if task_work::watched().await? {
        return Ok(());
    }
    run_tasks(laravel::config().section::<Server>(), false).await
}

/// Jellyfin's `IntervalTrigger`: a task that never ran waits an hour, else they would all start with the first server.
const FIRST_RUN: i64 = 3600;

/// The first tick of the HTTP server in `src/app.rs` runs the StartupTrigger tasks; later ticks do nothing.
pub async fn boot() -> laravel::Result<()> {
    if STARTED.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let config = laravel::config();
    run_tasks(config.section::<Server>(), true).await
}

async fn run_tasks(server: &Server, boot: bool) -> laravel::Result<()> {
    let mut stored = load_state(server).await?;
    let now = laravel::now().with_time_zone(laravel::time::tz::TimeZone::system());
    let mut ran = false;
    for &Spec { id, triggers, .. } in &TASKS {
        let last = stored.last_run.get(id).copied();
        let list = stored.triggers.get(id).map_or(triggers, Vec::as_slice);
        if last.is_none() && !boot && list.iter().any(|t| matches!(t, Trigger::IntervalTrigger { .. })) {
            let second = now.timestamp().as_second();
            let first = *stored.first_run.entry(id.to_owned()).or_insert_with(|| {
                ran = true;
                second + FIRST_RUN
            });
            if second < first {
                continue;
            }
        }
        let fires = list.iter().any(|t| due(t, &now, last, boot));
        if fires {
            start(id).await?;
            stored.last_run.insert(id.to_owned(), now.timestamp().as_second());
            ran = true;
        }
    }
    if ran {
        save_state(&stored).await?;
    }
    Ok(())
}
