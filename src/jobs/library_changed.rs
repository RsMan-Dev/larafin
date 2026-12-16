use laravel::queue::{Queueable, job};
use laravel::str::Uuid;

use crate::jobs::scan_library;

/// A file of a library changed: the scan runs once the folder has been quiet for a minute; later changes replace this job.
#[derive(Queueable)]
pub struct LibraryChanged {
    pub library_id: Uuid,
}

#[job(debounce_for = 60.seconds())]
impl LibraryChanged {
    fn debounce_id(&self) -> Uuid {
        self.library_id
    }

    async fn handle(self) -> laravel::Result<()> {
        scan_library::dispatch_once(self.library_id).await?;
        Ok(())
    }
}
