//! The mark a playback leaves for the scheduled tasks: while it is held, the tasks that read the library wait.

use laravel::cache;
use laravel::prelude::*;

/// Held while a playback reports, and shortly after its last report.
pub const WATCHED: &str = "tasks:watched";

/// A playback reports: the scheduled tasks wait.
pub(crate) async fn note_playback() -> laravel::Result<()> {
    cache::put(WATCHED, true, 2.minutes()).await
}
