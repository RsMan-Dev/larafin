use laravel::event::{Event, listener};
use laravel::queue::events::{JobFailed, JobOutcome, JobProcessed};

use crate::events::ExampleEvent;
use crate::models::Activity;

#[listener]
pub async fn handle_example(event: Event<ExampleEvent>) {
    tracing::info!(id = event.id, "Example event received");
}

/// The job behind the scheduled task "Scan Media Library": one per library scan, not per trickplay item.
fn scheduled(job: &str) -> bool {
    job.rsplit("::").next() == Some("ScanLibrary")
}

#[listener]
pub async fn log_task_completed(event: Event<JobProcessed>) -> laravel::Result<()> {
    if scheduled(&event.job.name) && event.outcome == JobOutcome::Succeeded {
        Activity::log("ScheduledTaskCompleted", "Scan Media Library completed".to_owned(), None, None).await?;
    }
    Ok(())
}

#[listener]
pub async fn log_task_failed(event: Event<JobFailed>) -> laravel::Result<()> {
    if scheduled(&event.job.name) {
        Activity::log("ScheduledTaskFailed", format!("Scan Media Library failed: {}", event.error), None, None).await?;
    }
    Ok(())
}
