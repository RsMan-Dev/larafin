//! The run of the scheduled tasks by themselves: the startup ones at the first tick of the server, the others each minute by their triggers.

use std::sync::atomic::{AtomicBool, Ordering};

use laravel::container::singleton;

use larafin_preferences::Preferences;

use crate::catalog::{Spec, TASKS};
use crate::launch::start;
use crate::state::{load_state, save_state};
use crate::triggers::{Trigger, due};

/// Whether the startup tasks ran: the first tick of the server runs them, later ticks do nothing.
pub(crate) struct Startup {
    started: AtomicBool,
}

#[singleton]
async fn startup() -> laravel::Result<Startup> {
    Ok(Startup { started: AtomicBool::new(false) })
}

/// Run every minute by the HTTP server (`src/app.rs`). Nothing starts while someone watches: an interval's task starts after.
pub async fn run_due() -> laravel::Result<()> {
    if larafin_jobs::watched().await? {
        return Ok(());
    }
    let prefs = laravel::resolve::<Preferences>().await?;
    run_tasks(&prefs, false).await
}

/// Jellyfin's `IntervalTrigger`: a task that never ran waits an hour, else they would all start with the first server.
pub(crate) const FIRST_RUN: i64 = 3600;

/// The first tick of the HTTP server in `src/app.rs` runs the StartupTrigger tasks; later ticks do nothing.
pub async fn boot() -> laravel::Result<()> {
    if laravel::resolve::<Startup>().await?.started.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    let prefs = laravel::resolve::<Preferences>().await?;
    run_tasks(&prefs, true).await
}

pub(crate) async fn run_tasks(prefs: &Preferences, boot: bool) -> laravel::Result<()> {
    let mut stored = load_state(prefs).await?;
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
