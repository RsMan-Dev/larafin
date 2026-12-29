//! The library scans: a scan adds the items of a library and queues the work each new item needs, and a change to the files of a library queues one scan once the folder has been quiet.

use laravel::cache;
use laravel::config::Section;
use laravel::db::{self, col};
use laravel::queue::{Attempt, IntoMiddleware, Next, Queueable, job, middleware};
use laravel::str::Uuid;
use laravel::time::{Timestamp, ToSpan};

use crate::identify_item::IdentifyItem;
use crate::refresh_item::RefreshItem;
use crate::trickplay::GenerateTrickplay;
use crate::video_frames::{ExtractChapterImages, ExtractPrimary};
use larafin_db::{Item, Library};
use larafin_settings::Transcoding;

const DAY: i64 = 86_400;

#[derive(Queueable)]
pub struct ScanLibrary {
    pub library_id: Uuid,
}

/// Whether a scan of the library runs now: its lock is held while `handle` works.
pub async fn scanning(library_id: Uuid) -> laravel::Result<bool> {
    cache::lock(&format!("scan-library:{library_id}"), 12.hours())?.is_locked().await
}

/// Whether a scan of the library waits in the queue. A reserved job is running now and does not count.
pub async fn queued(library_id: Uuid) -> laravel::Result<bool> {
    let waiting = col("payload").contains("ScanLibrary") & col("payload").contains(library_id.to_string()) & col("reserved_at").is_null();
    Ok(db::table("jobs").filter(waiting).count().await? > 0)
}

/// Queues a scan of the library unless one already waits: a change during a scan queues one more, a burst of changes one.
pub async fn dispatch_once(library_id: Uuid) -> laravel::Result<()> {
    if !queued(library_id).await? {
        ScanLibrary { library_id }.dispatch().await?;
    }
    Ok(())
}

/// One scan of a library at a time: two would create the same items, whose ids come from their paths. The second
/// waits for the first, so the changes made meanwhile are still read.
#[middleware]
async fn one_scan_per_library(attempt: &Attempt, next: Next, library_id: Uuid) -> laravel::Result<()> {
    if cache::lock(&format!("scan-library:{library_id}"), 12.hours())?.get(|| next.run()).await?.is_none() {
        attempt.release(1.minutes());
    }
    Ok(())
}

#[job(name = "app::jobs::scan_library::ScanLibrary", timeout = 12.hours(), retry_for = 1.days(), max_errors = 1)]
impl ScanLibrary {
    fn middleware(&self) -> impl IntoMiddleware {
        one_scan_per_library(self.library_id)
    }

    async fn handle(self, transcoding: Section<Transcoding>) -> laravel::Result<()> {
        let library = Library::find_or_fail(self.library_id).await?;
        let counts = larafin_scan::scan(&library, &transcoding.ffprobe).await?;
        let option = |name: &str| library.options.as_ref().is_some_and(|o| o[name].as_bool() == Some(true));
        let (chapters, trickplay) = (option("ExtractChapterImagesDuringLibraryScan"), option("ExtractTrickplayImagesDuringLibraryScan") && option("EnableTrickplayImageExtraction"));
        for item_id in counts.added_ids {
            // The provider's poster first: a frame of the video is only the fallback when no picture comes.
            IdentifyItem { item_id }.dispatch().await?;
            ExtractPrimary { item_id }.dispatch().await?;
            if chapters {
                ExtractChapterImages { item_id }.dispatch().await?;
            }
            if trickplay {
                GenerateTrickplay { item_id }.dispatch().await?;
            }
        }
        retry_unmatched(&library).await?;
        let days = library.options.as_ref().and_then(|o| o["AutomaticRefreshIntervalDays"].as_i64()).unwrap_or(0);
        if days > 0 {
            refresh_stale(&library, days).await?;
        }
        Ok(())
    }
}

/// Looks up again the films and series no provider knows yet, at most once a day: TMDB, or how larafin searches it, may have
/// changed since.
async fn retry_unmatched(library: &Library) -> laravel::Result<()> {
    let cutoff = Timestamp::from_second(laravel::now().timestamp().as_second() - DAY)?;
    let unknown = Item::provider_ids.is_null() & Item::primary_version_id.is_null() & Item::lock_data.eq(false);
    let asked = Item::refreshed_at.is_null() | Item::refreshed_at.lt(cutoff);
    for item_id in Item::query().filter(Item::library_id.eq(library.id) & Item::kind.is_in(["Movie", "Series"]) & unknown & asked).pluck(Item::id).await? {
        IdentifyItem { item_id }.dispatch().await?;
    }
    Ok(())
}

/// Refreshes the unlocked items of a library not refreshed for `days` days, or never: Jellyfin's `AutomaticRefreshIntervalDays`.
async fn refresh_stale(library: &Library, days: i64) -> laravel::Result<()> {
    let cutoff = Timestamp::from_second(laravel::now().timestamp().as_second() - days * DAY)?;
    let kinds = ["Movie", "Series", "MusicAlbum", "MusicArtist", "Video"];
    let stale = Item::query().filter(Item::library_id.eq(library.id) & Item::lock_data.eq(false) & Item::kind.is_in(kinds) & (Item::refreshed_at.is_null() | Item::refreshed_at.lt(cutoff))).pluck(Item::id).await?;
    for item_id in stale {
        RefreshItem { item_id, replace_all_metadata: false, replace_all_images: false, full_refresh: false, regenerate_trickplay: false, alone: false }.dispatch().await?;
    }
    Ok(())
}

/// A file of a library changed: the scan runs once the folder has been quiet for a minute; later changes replace this job.
#[derive(Queueable)]
pub struct LibraryChanged {
    pub library_id: Uuid,
}

#[job(name = "app::jobs::library_changed::LibraryChanged", debounce_for = 60.seconds())]
impl LibraryChanged {
    fn debounce_id(&self) -> Uuid {
        self.library_id
    }

    async fn handle(self) -> laravel::Result<()> {
        dispatch_once(self.library_id).await?;
        Ok(())
    }
}
