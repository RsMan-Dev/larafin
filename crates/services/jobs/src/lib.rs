//! The background jobs of larafin: the library scans and the items they add, the metadata and pictures fetched for items, the trickplay and chapter images made from their files, the live TV guide, and Jellyfin's scheduled tasks.

mod identify_item;
mod provider;
mod refresh_guide;
mod refresh_item;
mod scan_library;
mod task_cleanup;
mod task_downloads;
mod task_media;
mod task_work;
mod trickplay;
mod video_frames;

pub use identify_item::IdentifyItem;
pub use provider::JobsServiceProvider;
pub use refresh_guide::RefreshGuide;
pub use refresh_item::{RefreshItem, merge_metadata};
pub use scan_library::{LibraryChanged, ScanLibrary, dispatch_once, queued, scanning};
pub use task_work::{Outcome, RunTask, cancel_key, execute, outcome_key, watched};
pub use trickplay::GenerateTrickplay;
pub use video_frames::{ExtractChapterImages, ExtractPrimary};
