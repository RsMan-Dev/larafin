//! Scheduled tasks: Jellyfin's list. The library scan, trickplay and the guide queue their own jobs; every other task
//! runs as one `RunTask` job (see `task_work`), which keeps its progress and outcome.

use std::sync::atomic::{AtomicBool, Ordering};

use laravel::config::Section;
use laravel::db::{self, col};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};

use super::dashboard::{save, section};
use crate::config::server::Server;
use crate::jellyfin::strings;
use crate::jellyfin::task_work::{self, Outcome};
use crate::jobs::{GenerateTrickplay, RefreshGuide, RunTask, ScanLibrary};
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
    spec("AudioNormalization", "TaskAudioNormalization", "AudioNormalization", "RunTask", LIBRARY, DAY),
    spec("RefreshChapterImages", "TaskRefreshChapterImages", "RefreshChapterImages", "RunTask", LIBRARY, &[Builtin::DailyTrigger { time_of_day_ticks: 2 * HOUR, max_runtime_ticks: Some(4 * HOUR) }]),
    spec("CleanActivityLog", "TaskCleanActivityLog", "CleanActivityLog", "RunTask", MAINTENANCE, &[]),
    spec("CleanupUserDataTask", "CleanupUserDataTask", "CleanupUserDataTask", "RunTask", MAINTENANCE, &[]),
    spec("DeleteCacheFiles", "TaskCleanCache", "DeleteCacheFiles", "RunTask", MAINTENANCE, DAY),
    spec("CleanLogFiles", "TaskCleanLogs", "CleanLogFiles", "RunTask", MAINTENANCE, DAY),
    spec("DeleteTranscodeFiles", "TaskCleanTranscode", "DeleteTranscodeFiles", "RunTask", MAINTENANCE, STARTUP_AND_DAY),
    spec("TaskExtractMediaSegments", "TaskExtractMediaSegments", "TaskExtractMediaSegments", "RunTask", LIBRARY, &[Builtin::IntervalTrigger { interval_ticks: 12 * HOUR }]),
    spec("OptimizeDatabaseTask", "TaskOptimizeDatabase", "OptimizeDatabaseTask", "RunTask", MAINTENANCE, &[Builtin::IntervalTrigger { interval_ticks: 6 * HOUR }]),
    spec("RefreshPeople", "TaskRefreshPeople", "RefreshPeople", "RunTask", LIBRARY, &[Builtin::IntervalTrigger { interval_ticks: 168 * HOUR }]),
    spec("PluginUpdates", "TaskUpdatePlugins", "PluginUpdates", "RunTask", "TasksApplicationCategory", STARTUP_AND_DAY),
    spec("scan", "TaskRefreshLibrary", "RefreshLibrary", "ScanLibrary", LIBRARY, &[Builtin::IntervalTrigger { interval_ticks: 12 * HOUR }]),
    spec("KeyframeExtraction", "TaskKeyframeExtractor", "KeyframeExtraction", "RunTask", LIBRARY, &[]),
    // Jellyfin leaves the guide and TMDb tasks untranslated; an unknown key reads as itself.
    Spec { description: "Downloads channel information from live tv services.", ..spec("guide", "Refresh Guide", "RefreshGuide", "RefreshGuide", "Live TV", DAY) },
    spec("RefreshInternetChannels", "TaskRefreshChannels", "RefreshInternetChannels", "RunTask", "TasksChannelsCategory", DAY),
    spec("DownloadLyrics", "TaskDownloadMissingLyrics", "DownloadLyrics", "RunTask", LIBRARY, DAY),
    Spec {
        description: "Checks TheMovieDb for newly announced episodes and creates virtual entries for unaired and missing episodes, according to the TMDb plugin settings. When both options are disabled, removes any virtual entries previously created.",
        ..spec("TmdbRefreshUpcomingEpisodes", "Refresh upcoming and missing episodes (TheMovieDb)", "TmdbRefreshUpcomingEpisodes", "RunTask", "Library", &[Builtin::IntervalTrigger { interval_ticks: 168 * HOUR }])
    },
    spec("trickplay", "TaskRefreshTrickplayImages", "RefreshTrickplayImages", "GenerateTrickplay", LIBRARY, &[Builtin::DailyTrigger { time_of_day_ticks: 3 * HOUR, max_runtime_ticks: None }]),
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
    current_progress_percentage: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    last_execution_result: Option<LastResult>,
}

/// The last run: a `RunTask` task's own outcome; for the tasks that queue jobs, the last start, as both times.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct LastResult {
    #[serde(flatten)]
    outcome: Outcome,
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

/// Whether a payload is one of the task's jobs; `RunTask` payloads also carry the task id.
fn of_task(payload: &str, id: &str, job: &str) -> bool {
    payload.contains(job) && (job != "RunTask" || payload.contains(&format!("\"{id}\"")))
}

/// `Running` while the task's jobs wait in the queue or its `RunTask` works; `Cancelling` once stopped meanwhile.
async fn task(id: &str, stored: &Value, server: &Server) -> laravel::Result<ScheduledTask> {
    let &Spec { id, name, key, job, description, category, triggers } = describe(id)?;
    let description = match description {
        "" if name == "TaskCleanLogs" => strings::server("TaskCleanLogsDescription", &[&section("system", server).await?["LogFileRetentionDays"].to_string()]).await?,
        "" => strings::server(&format!("{name}Description"), &[]).await?,
        text => text.to_owned(),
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
    let triggers = match stored["triggers"][id].as_array() {
        Some(list) => Shown::Saved(list.clone()),
        None => Shown::Default(triggers),
    };
    let outcome = match job {
        "RunTask" => laravel::cache::get::<Outcome>(&task_work::outcome_key(id)).await?,
        _ => stored["last_run"][id].as_i64().and_then(|s| laravel::time::Timestamp::from_second(s).ok()).map(|at| Outcome {
            start_time_utc: at.to_string(),
            end_time_utc: at.to_string(),
            status: "Completed".to_owned(),
            error_message: None,
        }),
    };
    let last_execution_result = outcome.map(|outcome| LastResult { outcome, name: name.clone(), key, id: public_id(key) });
    let current_progress_percentage = progress.filter(|_| queued);
    Ok(ScheduledTask { name, state, id: public_id(key), key, category, description, is_hidden, triggers, current_progress_percentage, last_execution_result })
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
    let id = describe(&id)?.id;
    start(id).await?;
    let mut stored = section("tasks", &server).await?;
    stored["last_run"][id] = json!(laravel::now().timestamp().as_second());
    save("tasks", &stored).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Starts the task's jobs; a `RunTask` task already queued or running is left alone, as Jellyfin does.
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
        id => {
            let payloads: Vec<String> = db::table("jobs").pluck("payload").await?;
            let busy = laravel::cache::get::<f64>(&task_work::progress_key(id)).await?.is_some() || payloads.iter().any(|p| of_task(p, id, "RunTask"));
            if !busy {
                RunTask { id: id.to_owned() }.dispatch().await?;
            }
        }
    }
    Ok(())
}

/// `DELETE /ScheduledTasks/Running/{id}`: drops the jobs still waiting; a running `RunTask` stops at its next
/// progress report, other started jobs finish.
pub async fn stop(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let &Spec { id, job, .. } = describe(&id)?;
    if job == "RunTask" {
        if laravel::cache::get::<f64>(&task_work::progress_key(&id)).await?.is_some() {
            laravel::cache::put(&task_work::cancel_key(&id), true, 1.days()).await?;
        }
        db::table("jobs").filter(col("payload").contains(job) & col("payload").contains(format!("\"{id}\""))).delete().await?;
    } else {
        db::table("jobs").filter(col("payload").contains(job)).delete().await?;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /ScheduledTasks/{id}/Triggers` with the whole list.
pub async fn triggers(Authenticated(me): Authenticated<User>, Params(id): Params<String>, server: Section<Server>, request: Request) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let id = describe(&id)?.id;
    let list: Value = request.json()?;
    let valid = list.as_array().is_some_and(|l| l.iter().all(|t| ["DailyTrigger", "WeeklyTrigger", "IntervalTrigger", "StartupTrigger"].contains(&t["Type"].as_str().unwrap_or_default())));
    if !valid {
        return Err(laravel::abort(400));
    }
    let mut stored = section("tasks", &server).await?;
    stored["triggers"][id] = list;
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
