//! The live TV guide's refresh, run as a job by the `guide` scheduled task.

use laravel::queue::{Queueable, job};

use larafin_db::SeriesTimer;

/// Downloads the tuners' channels and the listing providers' programmes; started by the `guide` task.
#[derive(Queueable)]
pub struct RefreshGuide;

#[job(name = "app::jobs::refresh_guide::RefreshGuide", timeout = 2.hours())]
impl RefreshGuide {
    async fn handle(self) -> laravel::Result<()> {
        larafin_live_tv::refresh().await?;
        SeriesTimer::schedule_all().await
    }
}
