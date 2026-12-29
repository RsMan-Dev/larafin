//! The tasks of the enabled extensions, listed under their manifests and timed as larafin's own tasks are.

use std::sync::Arc;

use larafin_extensions::{Extension, TaskSpec};

use crate::catalog::{HOUR, public_id};
use crate::list::{LastResult, ScheduledTask, Shown, completed};
use crate::triggers::Trigger;

/// An extension's task as the list shows it: its key is `extension:<id>:<name>`, its category the extension's name.
pub(crate) fn extension_key(extension: &str, name: &str) -> String {
    format!("extension:{extension}:{name}")
}

/// The enabled extensions' tasks, in the order of their manifests.
pub(crate) fn extension_tasks() -> Vec<(Arc<Extension>, TaskSpec)> {
    let mut tasks = Vec::new();
    for extension in larafin_extensions::with_hook("tasks") {
        for spec in extension.manifest.tasks.clone() {
            tasks.push((extension.clone(), spec));
        }
    }
    tasks
}

pub(crate) fn find_extension_task(id: &str) -> Option<(Arc<Extension>, TaskSpec)> {
    let id = id.to_ascii_lowercase().replace('-', "");
    extension_tasks().into_iter().find(|(e, t)| public_id(&extension_key(&e.manifest.id, &t.name)) == id)
}

/// The name and category come from the extension's texts in the request's language, else from its manifest.
pub(crate) async fn extension_info(extension: &Extension, spec: &TaskSpec) -> laravel::Result<ScheduledTask> {
    let culture = laravel::resolve::<larafin_preferences::Preferences>().await?.ui_culture().await?;
    let texts = extension.strings.get(culture.split('-').next().unwrap_or("en"));
    let text = |path: &str| texts.and_then(|t| t.pointer(path)).and_then(|v| v.as_str()).map(str::to_owned);
    let name = text(&format!("/manifest/tasks/{}", spec.name)).unwrap_or_else(|| if spec.title.is_empty() { spec.name.clone() } else { spec.title.clone() });
    let category = text("/manifest/name").unwrap_or_else(|| extension.manifest.name.clone());
    let key = extension_key(&extension.manifest.id, &spec.name);
    let progress: Option<f64> = laravel::cache::get(&larafin_task_progress::progress_key(&key)).await?;
    let queued = larafin_extensions::running(&key).await?;
    let triggers = match spec.hours {
        0 => Vec::new(),
        hours => vec![Trigger::IntervalTrigger { interval_ticks: i64::from(hours) * HOUR, max_runtime_ticks: None }],
    };
    let last = larafin_extensions::value(&extension.manifest.id, &format!(":ran:{}", spec.name)).await?.and_then(|b| String::from_utf8(b).ok()?.parse::<i64>().ok());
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
