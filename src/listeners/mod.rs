use laravel::event::{Event, listener};
use laravel::model::{Created, Deleted};
use laravel::queue::events::JobFailed;

use larafin_db::{Activity, Document, Item};
use larafin_preferences::{Preferences, PreferencesSaved};

/// The job behind the scheduled task "Scan Media Library": one per library scan, not per trickplay item.
fn scheduled(job: &str) -> bool {
    job.rsplit("::").next() == Some("ScanLibrary")
}

#[listener]
pub async fn log_task_failed(event: Event<JobFailed>) -> laravel::Result<()> {
    if scheduled(&event.job.name) {
        let task = larafin_server_text::server("TaskRefreshLibrary", &[]).await?;
        Activity::log("ScheduledTaskFailed", larafin_server_text::server("ScheduledTaskFailedWithName", &[&task]).await?, None, None, None).await?;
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

/// A saved system section that changes the rating country rescores every item: their inherited ratings follow the new scale.
#[listener(at_dispatch)]
pub async fn rebuild_ratings_on_country_change(event: Event<PreferencesSaved>) -> laravel::Result<()> {
    let Some(before) = &event.previous_country else { return Ok(()) };
    if *before != laravel::resolve::<Preferences>().await?.rating_country().await? {
        Item::rebuild_inherited().await?;
    }
    Ok(())
}
