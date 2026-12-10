use laravel::event::{Event, listener};
use laravel::queue::events::JobFailed;

use crate::jellyfin::strings;
use laravel::model::{Created, Deleted};

use crate::models::{Activity, Document, Item};

/// The job behind the scheduled task "Scan Media Library": one per library scan, not per trickplay item.
fn scheduled(job: &str) -> bool {
    job.rsplit("::").next() == Some("ScanLibrary")
}

#[listener]
pub async fn log_task_failed(event: Event<JobFailed>) -> laravel::Result<()> {
    if scheduled(&event.job.name) {
        let task = strings::server("TaskRefreshLibrary", &[]).await?;
        Activity::log("ScheduledTaskFailed", strings::server("ScheduledTaskFailedWithName", &[&task]).await?, None, None, None).await?;
    }
    Ok(())
}

/// A deleted item's media document goes with it.
#[listener]
pub async fn release_item_documents(event: Event<Deleted<Item>>) -> laravel::Result<()> {
    Document::release([event.model.media_id]).await;
    Ok(())
}

/// A created item with tags or studios gets its `item_values` rows, as an update does.
#[listener]
pub async fn sync_item_values(event: Event<Created<Item>>) -> laravel::Result<()> {
    if event.model.tags.iter().chain(event.model.studios.iter()).any(|list| !list.is_empty()) {
        event.model.sync_values().await?;
    }
    Ok(())
}
