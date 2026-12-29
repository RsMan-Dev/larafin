//! The extensions' scheduled tasks: one run of each at a time, however it was started, and the hourly schedule that starts the due ones.

use laravel::container::Inject;
use std::sync::Arc;

use super::registry::{Extension, with_hook};
use super::service::Extensions;
use super::store::{put, value};

/// Frees its task's place when the run ends, even by a panic. It holds the service rather than a lock, since `Drop` cannot await.
pub(crate) struct Running {
    extensions: Inject<Extensions>,
    progress: String,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.extensions.running.lock().unwrap().remove(&self.progress);
    }
}

/// Whether a task is running, by its progress key `extension:<id>:<name>`.
pub async fn running(progress: &str) -> laravel::Result<bool> {
    Ok(laravel::resolve::<Extensions>().await?.running.lock().unwrap().contains(progress))
}

/// Runs one of an extension's tasks to its end, its progress kept as the scheduled tasks keep theirs.
pub async fn run_task(extension: Arc<Extension>, name: String) {
    let progress = format!("extension:{}:{name}", extension.manifest.id);
    let extensions = match laravel::resolve::<Extensions>().await {
        Ok(extensions) => extensions,
        Err(error) => {
            tracing::error!(%error, extension = extension.manifest.id, task = name, "extension task not started");
            return;
        }
    };
    if !extensions.running.lock().unwrap().insert(progress.clone()) {
        return;
    }
    let _running = Running { extensions, progress: progress.clone() };
    if let Err(error) = crate::calls::run_task(&extension, &name, &progress).await {
        tracing::error!(%error, extension = extension.manifest.id, task = name, "extension task failed");
    }
    let finished = laravel::now().timestamp().as_second().to_string().into_bytes();
    drop(put(&extension.manifest.id, &format!(":ran:{name}"), finished).await);
}

/// Hourly: starts the extensions' tasks whose period has passed since they last ran.
pub async fn schedule() -> laravel::Result<()> {
    let now = laravel::now().timestamp().as_second();
    for extension in with_hook("tasks") {
        for task in extension.manifest.tasks.iter().filter(|t| t.hours > 0) {
            let ran = value(&extension.manifest.id, &format!(":ran:{}", task.name)).await?.and_then(|b| String::from_utf8(b).ok()?.parse::<i64>().ok());
            if ran.is_none_or(|at| now - at >= i64::from(task.hours) * 3600) {
                // Marked now, so a long run is not started twice.
                put(&extension.manifest.id, &format!(":ran:{}", task.name), now.to_string().into_bytes()).await?;
                laravel::task::spawn(run_task(extension.clone(), task.name.clone()));
            }
        }
    }
    Ok(())
}
