//! Scheduled tasks: Jellyfin's list. The library scan, trickplay and the guide queue their own jobs; every other task
//! runs as one `RunTask` job (see `task_work`), which keeps its progress and outcome.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};

use laravel::config::Section;
use laravel::db::{self, col};
use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::stream::{StreamExt, TryStreamExt};
use serde::{Deserialize, Serialize};

use super::dashboard::{save, section};
use crate::config::server::Server;
use crate::jellyfin::defaults;
use crate::jellyfin::strings;
use crate::jobs::task_work::{self, Outcome};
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
    triggers: &'static [Trigger],
}

const fn spec(id: &'static str, name: &'static str, key: &'static str, job: &'static str, category: &'static str, triggers: &'static [Trigger]) -> Spec {
    Spec { id, name, key, job, description: "", category, triggers }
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
    // Jellyfin leaves the guide and TMDb tasks untranslated; an unknown key reads as itself.
    Spec { description: "Downloads channel information from live tv services.", ..spec("guide", "Refresh Guide", "RefreshGuide", "RefreshGuide", "Live TV", DAY) },
    spec("RefreshInternetChannels", "TaskRefreshChannels", "RefreshInternetChannels", "RunTask", "TasksChannelsCategory", DAY),
    spec("DownloadLyrics", "TaskDownloadMissingLyrics", "DownloadLyrics", "RunTask", LIBRARY, DAY),
    Spec {
        description: "Checks TheMovieDb for newly announced episodes and creates virtual entries for unaired and missing episodes, according to the TMDb plugin settings. When both options are disabled, removes any virtual entries previously created.",
        ..spec("TmdbRefreshUpcomingEpisodes", "Refresh upcoming and missing episodes (TheMovieDb)", "TmdbRefreshUpcomingEpisodes", "RunTask", "Library", &[Trigger::IntervalTrigger { interval_ticks: 168 * HOUR, max_runtime_ticks: None }])
    },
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
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct LastResult {
    #[serde(flatten)]
    outcome: Outcome,
    name: String,
    key: &'static str,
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
    let &Spec { id, name, key, job, description, category, triggers } = describe(id)?;
    let description = match description {
        "" if name == "TaskCleanLogs" => strings::server("TaskCleanLogsDescription", &[&section("system", server).await?["LogFileRetentionDays"].to_string()]).await?,
        "" => strings::server(&format!("{name}Description"), &[]).await?,
        text => text.to_owned(),
    };
    let (name, category) = (strings::server(name, &[]).await?, strings::server(category, &[]).await?);
    let progress_key = task_work::progress_key(id);
    let (progress, run_outcome) = tokio::try_join!(laravel::cache::get::<f64>(&progress_key), async {
        if job == "RunTask" { laravel::cache::get::<Outcome>(&task_work::outcome_key(id)).await } else { Ok(None) }
    })?;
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
        "RunTask" => run_outcome,
        _ => stored.last_run.get(id).copied().and_then(|s| laravel::time::Timestamp::from_second(s).ok()).map(|at| Outcome {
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
    let tasks = laravel::stream::iter(TASKS.map(|spec| task(spec.id, &stored, &server))).buffered(TASKS.len()).try_collect::<Vec<_>>().await?;
    // Every task is enabled, as in Jellyfin.
    let list = tasks.into_iter().filter(|task| filter.is_hidden.is_none_or(|h| h == task.is_hidden) && filter.is_enabled).collect();
    Ok(Json(list))
}

/// `GET /ScheduledTasks/{id}`
pub async fn show(Authenticated(me): Authenticated<User>, Params(id): Params<String>, server: Section<Server>) -> laravel::Result<Json<ScheduledTask>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    Ok(Json(task(&id, &load_state(&server).await?, &server).await?))
}

/// `POST /ScheduledTasks/Running/{id}`
pub async fn run(Authenticated(me): Authenticated<User>, Params(id): Params<String>, server: Section<Server>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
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
                ScanLibrary { library_id: library.id }.dispatch().await?;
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
    run_tasks(config.section::<Server>(), true).await
}

async fn run_tasks(server: &Server, boot: bool) -> laravel::Result<()> {
    let mut stored = load_state(server).await?;
    let now = laravel::now().with_time_zone(laravel::time::tz::TimeZone::system());
    let mut ran = false;
    for &Spec { id, triggers, .. } in &TASKS {
        let last = stored.last_run.get(id).copied();
        let fires = match stored.triggers.get(id) {
            Some(list) => list.iter().any(|t| due(t, &now, last, boot)),
            None => triggers.iter().any(|t| due(t, &now, last, boot)),
        };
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
