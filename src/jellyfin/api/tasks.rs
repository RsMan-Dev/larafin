//! Scheduled tasks: Jellyfin's list; larafin runs the library scan, trickplay and the guide, the others start and do nothing.

use std::sync::atomic::{AtomicBool, Ordering};

use laravel::config::Section;
use laravel::db::{self, col};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};

use super::dashboard::{save, section};
use crate::config::server::Server;
use crate::jellyfin::strings;
use crate::jobs::{GenerateTrickplay, RefreshGuide, ScanLibrary};
use crate::models::{Item, Library, TunerHost, User};
use crate::policies::AdminPolicy;

const TICKS_PER_SECOND: i64 = 10_000_000;
const HOUR: i64 = 36_000_000_000;
static STARTED: AtomicBool = AtomicBool::new(false);

/// One of Jellyfin's tasks; `job` names the queued job larafin runs for it, empty when larafin does nothing.
struct Spec {
    id: &'static str,
    name: &'static str,
    key: &'static str,
    job: &'static str,
    description: &'static str,
    category: &'static str,
    triggers: &'static [Builtin],
}

const fn spec(id: &'static str, name: &'static str, key: &'static str, job: &'static str, category: &'static str, triggers: &'static [Builtin]) -> Spec {
    Spec { id, name, key, job, description: "", category, triggers }
}

const LIBRARY: &str = "TasksLibraryCategory";
const MAINTENANCE: &str = "TasksMaintenanceCategory";
const DAY: &[Builtin] = &[Builtin::IntervalTrigger { interval_ticks: 24 * HOUR }];
const STARTUP_AND_DAY: &[Builtin] = &[Builtin::StartupTrigger, Builtin::IntervalTrigger { interval_ticks: 24 * HOUR }];

/// Jellyfin's tasks, in its order; the description key is the name key followed by `Description`.
const TASKS: [Spec; 20] = [
    spec("AudioNormalization", "TaskAudioNormalization", "AudioNormalization", "", LIBRARY, DAY),
    spec("RefreshChapterImages", "TaskRefreshChapterImages", "RefreshChapterImages", "", LIBRARY, &[Builtin::DailyTrigger { time_of_day_ticks: 2 * HOUR, max_runtime_ticks: Some(4 * HOUR) }]),
    spec("CleanActivityLog", "TaskCleanActivityLog", "CleanActivityLog", "", MAINTENANCE, &[]),
    spec("CleanupUserDataTask", "CleanupUserDataTask", "CleanupUserDataTask", "", MAINTENANCE, &[]),
    spec("DeleteCacheFiles", "TaskCleanCache", "DeleteCacheFiles", "", MAINTENANCE, DAY),
    spec("CleanLogFiles", "TaskCleanLogs", "CleanLogFiles", "", MAINTENANCE, DAY),
    spec("DeleteTranscodeFiles", "TaskCleanTranscode", "DeleteTranscodeFiles", "", MAINTENANCE, STARTUP_AND_DAY),
    spec("TaskExtractMediaSegments", "TaskExtractMediaSegments", "TaskExtractMediaSegments", "", LIBRARY, &[Builtin::IntervalTrigger { interval_ticks: 12 * HOUR }]),
    spec("OptimizeDatabaseTask", "TaskOptimizeDatabase", "OptimizeDatabaseTask", "", MAINTENANCE, &[Builtin::IntervalTrigger { interval_ticks: 6 * HOUR }]),
    spec("RefreshPeople", "TaskRefreshPeople", "RefreshPeople", "", LIBRARY, &[Builtin::IntervalTrigger { interval_ticks: 168 * HOUR }]),
    spec("PluginUpdates", "TaskUpdatePlugins", "PluginUpdates", "", "TasksApplicationCategory", STARTUP_AND_DAY),
    spec("scan", "TaskRefreshLibrary", "RefreshLibrary", "ScanLibrary", LIBRARY, &[Builtin::IntervalTrigger { interval_ticks: 12 * HOUR }]),
    spec("KeyframeExtraction", "TaskKeyframeExtractor", "KeyframeExtraction", "", LIBRARY, &[]),
    // Jellyfin leaves the guide and TMDb tasks untranslated; an unknown key reads as itself.
    Spec { description: "Downloads channel information from live tv services.", ..spec("guide", "Refresh Guide", "RefreshGuide", "RefreshGuide", "Live TV", DAY) },
    spec("RefreshInternetChannels", "TaskRefreshChannels", "RefreshInternetChannels", "", "TasksChannelsCategory", DAY),
    spec("DownloadLyrics", "TaskDownloadMissingLyrics", "DownloadLyrics", "", LIBRARY, DAY),
    Spec {
        description: "Checks TheMovieDb for newly announced episodes and creates virtual entries for unaired and missing episodes, according to the TMDb plugin settings. When both options are disabled, removes any virtual entries previously created.",
        ..spec("TmdbRefreshUpcomingEpisodes", "Refresh upcoming and missing episodes (TheMovieDb)", "TmdbRefreshUpcomingEpisodes", "", "Library", &[Builtin::IntervalTrigger { interval_ticks: 168 * HOUR }])
    },
    spec("trickplay", "TaskRefreshTrickplayImages", "RefreshTrickplayImages", "GenerateTrickplay", LIBRARY, &[Builtin::DailyTrigger { time_of_day_ticks: 3 * HOUR, max_runtime_ticks: None }]),
    spec("MoveTrickplayImages", "TaskMoveTrickplayImages", "MoveTrickplayImages", "", MAINTENANCE, &[]),
    spec("DownloadSubtitles", "TaskDownloadMissingSubtitles", "DownloadSubtitles", "", LIBRARY, DAY),
];

fn describe(id: &str) -> laravel::Result<&'static Spec> {
    TASKS.iter().find(|t| t.id == id).or_abort(404)
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct ScheduledTask {
    name: String,
    state: &'static str,
    id: String,
    key: &'static str,
    category: String,
    description: String,
    is_hidden: bool,
    triggers: Shown,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_execution_result: Option<LastResult>,
}

/// The last start; we do not follow the job to its end, so both times are the start.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct LastResult {
    start_time_utc: String,
    end_time_utc: String,
    status: &'static str,
    name: String,
    key: &'static str,
    id: String,
}

/// A trigger built in, shown with Jellyfin's field names.
#[derive(Serialize)]
#[serde(tag = "Type", rename_all_fields = "PascalCase")]
enum Builtin {
    IntervalTrigger { interval_ticks: i64 },
    DailyTrigger {
        time_of_day_ticks: i64,
        #[serde(skip_serializing_if = "Option::is_none")]
        max_runtime_ticks: Option<i64>,
    },
    StartupTrigger,
}

/// Jellyfin's triggers until the admin saves a list for the task; a saved empty list stays empty.
#[derive(Serialize)]
#[serde(untagged)]
enum Shown {
    Saved(Vec<Value>),
    Default(&'static [Builtin]),
}

/// The payloads of the queued jobs, read once per request: a task is `Running` when its job appears in one.
#[laravel::once]
async fn queued_payloads() -> laravel::Result<Vec<String>> {
    Ok(db::table("jobs").pluck("payload").await?)
}

/// `Running` while the task's jobs wait in the queue.
async fn task(id: &str, stored: &Value, server: &Server) -> laravel::Result<ScheduledTask> {
    let &Spec { name, key, job, description, category, triggers, .. } = describe(id)?;
    let description = match description {
        "" if name == "TaskCleanLogs" => strings::server("TaskCleanLogsDescription", &[&section("system", server).await?["LogFileRetentionDays"].to_string()]).await?,
        "" => strings::server(&format!("{name}Description"), &[]).await?,
        text => text.to_owned(),
    };
    let (name, category) = (strings::server(name, &[]).await?, strings::server(category, &[]).await?);
    let queued = !job.is_empty() && queued_payloads().await?.iter().any(|payload| payload.contains(job));
    // Jellyfin hides the guide without a tuner and the channels without a channel plugin, which larafin never has.
    let is_hidden = match id {
        "guide" => TunerHost::query().count().await? == 0,
        "RefreshInternetChannels" => true,
        _ => false,
    };
    let triggers = match stored["triggers"][id].as_array() {
        Some(list) => Shown::Saved(list.clone()),
        None => Shown::Default(triggers),
    };
    let last_execution_result = stored["last_run"][id].as_i64().and_then(|s| laravel::time::Timestamp::from_second(s).ok()).map(|at| LastResult {
        start_time_utc: at.to_string(),
        end_time_utc: at.to_string(),
        status: "Completed",
        name: name.clone(),
        key,
        id: id.to_owned(),
    });
    Ok(ScheduledTask { name, state: if queued { "Running" } else { "Idle" }, id: id.to_owned(), key, category, description, is_hidden, triggers, last_execution_result })
}

#[laravel::query]
pub struct Filter {
    is_hidden: Option<bool>,
    is_enabled: Option<bool>,
}

/// `GET /ScheduledTasks`
pub async fn index(Authenticated(me): Authenticated<User>, Query(filter): Query<Filter>, server: Section<Server>) -> laravel::Result<Json<Vec<ScheduledTask>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let stored = section("tasks", &server).await?;
    let mut list = Vec::new();
    for spec in &TASKS {
        let task = task(spec.id, &stored, &server).await?;
        // Every task is enabled, as in Jellyfin.
        if filter.is_hidden.is_none_or(|h| h == task.is_hidden) && filter.is_enabled != Some(false) {
            list.push(task);
        }
    }
    Ok(Json(list))
}

/// `GET /ScheduledTasks/{id}`
pub async fn show(Authenticated(me): Authenticated<User>, Params(id): Params<String>, server: Section<Server>) -> laravel::Result<Json<ScheduledTask>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    Ok(Json(task(&id, &section("tasks", &server).await?, &server).await?))
}

/// `POST /ScheduledTasks/Running/{id}`
pub async fn run(Authenticated(me): Authenticated<User>, Params(id): Params<String>, server: Section<Server>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    start(&id).await?;
    let mut stored = section("tasks", &server).await?;
    stored["last_run"][&id] = json!(laravel::now().timestamp().as_second());
    save("tasks", &stored).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Starts the task's jobs; the tasks larafin has no work for do nothing.
pub async fn start(id: &str) -> laravel::Result<()> {
    match describe(id)?.id {
        "scan" => {
            for library in Library::query().get().await? {
                ScanLibrary { library_id: library.id }.dispatch().await?;
            }
        }
        "trickplay" => {
            for item in Item::query().filter(Item::runtime_seconds.gt(0)).get().await? {
                if item.media.as_ref().is_some_and(|m| m.trickplay.is_none()) {
                    GenerateTrickplay { item_id: item.id }.dispatch().await?;
                }
            }
        }
        "guide" => {
            RefreshGuide.dispatch().await?;
        }
        _ => {}
    }
    Ok(())
}

/// `DELETE /ScheduledTasks/Running/{id}`: drops the jobs still waiting; one already started finishes.
pub async fn stop(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let job = describe(&id)?.job;
    if job.is_empty() {
        return Ok(StatusCode::NO_CONTENT);
    }
    db::table("jobs").filter(col("payload").contains(job)).delete().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /ScheduledTasks/{id}/Triggers` with the whole list.
pub async fn triggers(Authenticated(me): Authenticated<User>, Params(id): Params<String>, server: Section<Server>, request: Request) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    describe(&id)?;
    let list: Value = request.json()?;
    let valid = list.as_array().is_some_and(|l| l.iter().all(|t| ["DailyTrigger", "WeeklyTrigger", "IntervalTrigger", "StartupTrigger"].contains(&t["Type"].as_str().unwrap_or_default())));
    if !valid {
        return Err(laravel::abort(400));
    }
    let mut stored = section("tasks", &server).await?;
    stored["triggers"][&id] = list;
    save("tasks", &stored).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Whether a trigger fires at `minute` (server local time); intervals count from the last run.
pub fn due(trigger: &Value, now: laravel::time::ZonedDateTime, last_run: Option<i64>) -> bool {
    let minute_of_day = i64::from(now.hour()) * 60 + i64::from(now.minute());
    let at = trigger["TimeOfDayTicks"].as_i64().unwrap_or(0) / TICKS_PER_SECOND / 60;
    match trigger["Type"].as_str() {
        Some("DailyTrigger") => minute_of_day == at,
        Some("WeeklyTrigger") => minute_of_day == at && trigger["DayOfWeek"].as_str() == Some(&format!("{:?}", now.weekday())),
        Some("IntervalTrigger") => {
            let every = (trigger["IntervalTicks"].as_i64().unwrap_or(0) / TICKS_PER_SECOND).max(60);
            last_run.is_none_or(|last| now.timestamp().as_second() - last >= every)
        }
        _ => false,
    }
}

/// The same rules as `due`, for the built-in triggers.
fn due_builtin(trigger: &Builtin, now: &laravel::time::ZonedDateTime, last_run: Option<i64>, boot: bool) -> bool {
    match *trigger {
        Builtin::StartupTrigger => boot,
        _ if boot => false,
        Builtin::IntervalTrigger { interval_ticks } => last_run.is_none_or(|last| now.timestamp().as_second() - last >= interval_ticks / TICKS_PER_SECOND),
        Builtin::DailyTrigger { time_of_day_ticks, .. } => i64::from(now.hour()) * 60 + i64::from(now.minute()) == time_of_day_ticks / TICKS_PER_SECOND / 60,
    }
}

/// Run every minute by the scheduler.
pub async fn run_due(server: Section<Server>) -> laravel::Result<()> {
    run_tasks(&server, false).await
}

/// The first tick of the HTTP server in `src/app.rs` runs the StartupTrigger tasks; later ticks do nothing.
pub async fn boot() -> laravel::Result<()> {
    if STARTED.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let config = laravel::config();
    run_tasks(&config.section::<Server>(), true).await
}

async fn run_tasks(server: &Server, boot: bool) -> laravel::Result<()> {
    let mut stored = section("tasks", server).await?;
    let now = laravel::now().with_time_zone(laravel::time::tz::TimeZone::system());
    let mut ran = false;
    for &Spec { id, triggers, .. } in &TASKS {
        let last = stored["last_run"][id].as_i64();
        let fires = match stored["triggers"][id].as_array() {
            Some(list) => list.iter().any(|t| if boot { t["Type"].as_str() == Some("StartupTrigger") } else { due(t, now.clone(), last) }),
            None => triggers.iter().any(|t| due_builtin(t, &now, last, boot)),
        };
        if fires {
            start(id).await?;
            stored["last_run"][id] = json!(now.timestamp().as_second());
            ran = true;
        }
    }
    if ran {
        save("tasks", &stored).await?;
    }
    Ok(())
}
