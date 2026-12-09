use laravel::queue::{Queueable, job};

use crate::jellyfin::live_tv::guide;
use crate::models::SeriesTimer;

/// Downloads the tuners' channels and the listing providers' programmes; started by the `guide` task.
#[derive(Queueable)]
pub struct RefreshGuide;

#[job(timeout = 2.hours())]
impl RefreshGuide {
    async fn handle(self) -> laravel::Result<()> {
        guide::refresh().await?;
        SeriesTimer::schedule_all().await
    }
}
