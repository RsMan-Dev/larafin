//! The list and the detail of the scheduled tasks as the dashboard reads them: each task's name, state, triggers and last result.

use laravel::db;
use laravel::prelude::*;
use laravel::stream::{StreamExt, TryStreamExt};
use serde::Serialize;

use larafin_defaults::defaults;
use larafin_db::{AdminPolicy, TunerHost, User};
use larafin_jobs::Outcome;
use larafin_json::Json;
use larafin_preferences::Preferences;

use crate::catalog::{Spec, TASKS, describe, public_id};
use crate::extensions::{extension_info, extension_tasks, find_extension_task};
use crate::state::{TaskState, load_state};
use crate::triggers::Trigger;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ScheduledTask {
    pub(crate) name: String,
    pub(crate) state: &'static str,
    pub(crate) id: String,
    pub(crate) key: String,
    pub(crate) category: String,
    pub(crate) description: String,
    pub(crate) is_hidden: bool,
    pub(crate) triggers: Shown,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) current_progress_percentage: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) last_execution_result: Option<LastResult>,
}

/// The last run: a `RunTask` task's own outcome; for the tasks that queue jobs, the last start, as both times.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct LastResult {
    #[serde(flatten)]
    pub(crate) outcome: Outcome,
    pub(crate) name: String,
    pub(crate) key: String,
    pub(crate) id: String,
}

/// Jellyfin's triggers until the admin saves a list for the task; a saved empty list stays empty.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub(crate) enum Shown {
    Saved(Vec<Trigger>),
    Default(&'static [Trigger]),
}

/// The payloads of the queued jobs, read once per request: a task is `Running` when its job appears in one.
#[laravel::once]
pub(crate) async fn queued_payloads() -> laravel::Result<Vec<String>> {
    db::table("jobs").pluck("payload").await
}

/// Whether a payload is one of the task's jobs; `RunTask` payloads also carry the task id.
pub(crate) fn of_task(payload: &str, id: &str, job: &str) -> bool {
    payload.contains(job) && (job != "RunTask" || payload.contains(&format!("\"{id}\"")))
}

/// `Running` while the task's jobs wait in the queue or its `RunTask` works; `Cancelling` once stopped meanwhile.
pub(crate) async fn task(id: &str, stored: &TaskState, prefs: &Preferences) -> laravel::Result<ScheduledTask> {
    let &Spec { id, name, key, job, category, triggers } = describe(id)?;
    let description = match name {
        "TaskCleanLogs" => larafin_server_text::server("TaskCleanLogsDescription", &[&prefs.section("system").await?["LogFileRetentionDays"].to_string()]).await?,
        _ => larafin_server_text::server(&format!("{name}Description"), &[]).await?,
    };
    let (name, category) = (larafin_server_text::server(name, &[]).await?, larafin_server_text::server(category, &[]).await?);
    let progress: Option<f64> = laravel::cache::get(&larafin_task_progress::progress_key(id)).await?;
    let queued = progress.is_some() || queued_payloads().await?.iter().any(|payload| of_task(payload, id, job));
    let state = match queued {
        false => "Idle",
        true if laravel::cache::get::<bool>(&larafin_jobs::cancel_key(id)).await?.is_some() => "Cancelling",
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
        "RunTask" => laravel::cache::get::<Outcome>(&larafin_jobs::outcome_key(id)).await?,
        _ => completed(stored.last_run.get(id).copied()),
    };
    let last_execution_result = outcome.map(|outcome| LastResult { outcome, name: name.clone(), key: key.to_owned(), id: public_id(key) });
    let current_progress_percentage = progress.filter(|_| queued);
    Ok(ScheduledTask { name, state, id: public_id(key), key: key.to_owned(), category, description, is_hidden, triggers, current_progress_percentage, last_execution_result })
}

/// The last start of a task that queues jobs (or an extension's last run), shown as both its times.
pub(crate) fn completed(last: Option<i64>) -> Option<Outcome> {
    last.and_then(|s| laravel::time::Timestamp::from_second(s).ok()).map(|at| Outcome {
        start_time_utc: at.to_string(),
        end_time_utc: at.to_string(),
        status: "Completed".to_owned(),
        error_message: None,
    })
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Filter {
    pub(crate) is_hidden: Option<bool>,
    #[serde(default = "defaults::yes")]
    pub(crate) is_enabled: bool,
}

/// `GET /ScheduledTasks`
pub async fn index(Authenticated(me): Authenticated<User>, Query(filter): Query<Filter>, prefs: Inject<Preferences>) -> laravel::Result<Json<Vec<ScheduledTask>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let stored = load_state(&prefs).await?;
    let mut tasks = laravel::stream::iter(TASKS.map(|spec| task(spec.id, &stored, &prefs))).buffered(TASKS.len()).try_collect::<Vec<_>>().await?;
    for (extension, spec) in extension_tasks() {
        tasks.push(extension_info(&extension, &spec).await?);
    }
    // Every task is enabled, as in Jellyfin.
    let list = tasks.into_iter().filter(|task| filter.is_hidden.is_none_or(|h| h == task.is_hidden) && filter.is_enabled).collect();
    Ok(Json(list))
}

/// `GET /ScheduledTasks/{id}`
pub async fn show(Authenticated(me): Authenticated<User>, Params(id): Params<String>, prefs: Inject<Preferences>) -> laravel::Result<Json<ScheduledTask>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    if let Some((extension, spec)) = find_extension_task(&id) {
        return Ok(Json(extension_info(&extension, &spec).await?));
    }
    Ok(Json(task(&id, &load_state(&prefs).await?, &prefs).await?))
}
