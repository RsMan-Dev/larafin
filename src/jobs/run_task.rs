use laravel::queue::{Queueable, job};

use crate::jellyfin::task_work;

/// Runs one of Jellyfin's scheduled tasks larafin does in a single pass; the task keeps its own outcome.
#[derive(Queueable)]
pub struct RunTask {
    pub id: String,
}

/// A Jellyfin task walks the whole library: the worker's minute would cut it off.
#[job(timeout = 12.hours())]
impl RunTask {
    async fn handle(self) -> laravel::Result<()> {
        task_work::execute(&self.id).await
    }
}
