use laravel::config::Section;
use laravel::queue::{Queueable, job};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::config::transcoding::Transcoding;
use crate::jobs::{ExtractChapterImages, ExtractPrimary, GenerateTrickplay, IdentifyItem, RefreshItem};
use crate::models::{Item, Library};
use crate::scan;

const DAY: i64 = 86_400;

#[derive(Queueable)]
pub struct ScanLibrary {
    pub library_id: Uuid,
}

#[job(timeout = 12.hours())]
impl ScanLibrary {
    async fn handle(self, transcoding: Section<Transcoding>) -> laravel::Result<()> {
        let library = Library::find_or_fail(self.library_id).await?;
        let counts = scan::scan(&library, &transcoding.ffprobe).await?;
        let option = |name: &str| library.options.as_ref().is_some_and(|o| o[name].as_bool() == Some(true));
        let (chapters, trickplay) = (option("ExtractChapterImagesDuringLibraryScan"), option("ExtractTrickplayImagesDuringLibraryScan") && option("EnableTrickplayImageExtraction"));
        for item_id in counts.added_ids {
            ExtractPrimary { item_id }.dispatch().await?;
            IdentifyItem { item_id }.dispatch().await?;
            if chapters {
                ExtractChapterImages { item_id }.dispatch().await?;
            }
            if trickplay {
                GenerateTrickplay { item_id }.dispatch().await?;
            }
        }
        let days = library.options.as_ref().and_then(|o| o["AutomaticRefreshIntervalDays"].as_i64()).unwrap_or(0);
        if days > 0 {
            refresh_stale(&library, days).await?;
        }
        Ok(())
    }
}

/// Refreshes the unlocked items of a library not refreshed for `days` days, or never: Jellyfin's `AutomaticRefreshIntervalDays`.
async fn refresh_stale(library: &Library, days: i64) -> laravel::Result<()> {
    let cutoff = Timestamp::from_second(laravel::now().timestamp().as_second() - days * DAY)?;
    let kinds = ["Movie", "Series", "MusicAlbum", "MusicArtist", "Video"];
    let stale = Item::query().filter(Item::library_id.eq(library.id) & Item::lock_data.eq(false) & Item::kind.is_in(kinds) & (Item::refreshed_at.is_null() | Item::refreshed_at.lt(cutoff))).pluck(Item::id).await?;
    for item_id in stale {
        RefreshItem { item_id, replace_all_metadata: false, replace_all_images: false, full_refresh: false, regenerate_trickplay: false }.dispatch().await?;
    }
    Ok(())
}
