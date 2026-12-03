use laravel::queue::{Queueable, job};

use crate::jellyfin::live_tv::guide;

/// Downloads the tuners' channels and the listing providers' programmes; started by the `guide` task.
#[derive(Queueable)]
pub struct RefreshGuide;

#[job]
impl RefreshGuide {
    async fn handle(self) -> laravel::Result<()> {
        guide::refresh().await
    }
}
