use laravel::config::Section;
use laravel::queue::{Queueable, job};
use laravel::str::Uuid;

use crate::config::transcoding::Transcoding;
use crate::jobs::{ExtractPrimary, IdentifyItem};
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
        let counts = scan::scan(&library, &transcoding.ffprobe).await?;
        for item_id in counts.added_ids {
            ExtractPrimary { item_id }.dispatch().await?;
            IdentifyItem { item_id }.dispatch().await?;
        }
        Ok(())
    }
}
