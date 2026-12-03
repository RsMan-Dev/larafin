use laravel::config::Section;
use laravel::queue::{Queueable, job};
use laravel::str::Uuid;

use crate::config::transcoding::Transcoding;
use crate::models::Library;
use crate::scan;

#[derive(Queueable)]
pub struct ScanLibrary {
    pub library_id: Uuid,
}

#[job]
impl ScanLibrary {
    async fn handle(self, transcoding: Section<Transcoding>) -> laravel::Result<()> {
        let library = Library::find_or_fail(self.library_id).await?;
        scan::scan(&library, &transcoding.ffprobe).await?;
        Ok(())
    }
}
