//! Starts a scheduled task: the handler that runs it from the dashboard, the jobs it queues, and the stop that drops them.

use laravel::db::{self, col};
use laravel::http::NoContent;
use laravel::prelude::*;

use larafin_db::{AdminPolicy, Item, Library, User};
use larafin_jobs::{GenerateTrickplay, RefreshGuide, RunTask};
use larafin_preferences::Preferences;

use crate::catalog::{Spec, describe};
use crate::extensions::find_extension_task;
use crate::list::of_task;
use crate::state::{load_state, save_state};

/// `POST /ScheduledTasks/Running/{id}`
pub async fn run(Authenticated(me): Authenticated<User>, Params(id): Params<String>, prefs: Inject<Preferences>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    if let Some((extension, spec)) = find_extension_task(&id) {
        laravel::task::spawn(larafin_extensions::run_task(extension, spec.name));
        return Ok(NoContent);
    }
    let id = describe(&id)?.id;
    start(id).await?;
    let mut stored = load_state(&prefs).await?;
    stored.last_run.insert(id.to_owned(), laravel::now().timestamp().as_second());
    save_state(&stored).await?;
    Ok(NoContent)
}

/// Starts the task's jobs; a `RunTask` task already queued or running is left alone, as Jellyfin does.
pub(crate) async fn start(id: &str) -> laravel::Result<()> {
    match describe(id)?.id {
        "scan" => {
            for library in Library::query().get().await? {
                larafin_jobs::dispatch_once(library.id).await?;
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
        if laravel::cache::get::<f64>(&larafin_task_progress::progress_key(id)).await?.is_some() {
            laravel::cache::put(&larafin_jobs::cancel_key(id), true, 1.days()).await?;
        }
        db::table("jobs").filter(col("payload").contains(job) & col("payload").contains(format!("\"{id}\""))).delete().await?;
    } else {
        db::table("jobs").filter(col("payload").contains(job)).delete().await?;
    }
    Ok(NoContent)
}
