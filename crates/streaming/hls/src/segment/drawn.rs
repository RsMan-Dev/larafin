use std::path::Path;
use std::sync::PoisonError;

use laravel::container::Inject;
use laravel::str::Uuid;

use crate::hls::Plan;
use crate::job::Jobs;

/// A track being read: no longer once this is dropped, however the reading ends. It holds the service, which the drop
/// reaches without an application context.
struct Reading {
    jobs: Inject<Jobs>,
    track: (Uuid, u32),
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.jobs.reading.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.track);
    }
}

/// The subtitle a plan draws.
pub(crate) enum Drawn {
    /// As the plan names it: a picture track, or an external file.
    AsPlanned,
    /// Read from the film into the cache, under this key.
    Read(String),
    /// Being read, or unreadable: the film never waits for it, and it joins the picture once read.
    Late,
}

/// The embedded SubRip or ASS track `plan` draws, read apart: from the film, ffmpeg's filter reads the whole file before the
/// first picture. Its reading starts here when it was not made yet: the playlist calls this too, a second before a segment.
pub(crate) async fn drawn_track(jobs: Inject<Jobs>, ffmpeg: &str, file: &Path, item: Uuid, plan: &Plan) -> Drawn {
    let Some((track, _)) = plan.burn.as_ref().filter(|(track, _)| !track.is_external) else { return Drawn::AsPlanned };
    let ass = match track.codec.as_deref() {
        Some("subrip" | "srt") => false,
        Some("ass" | "ssa") => true,
        _ => return Drawn::AsPlanned,
    };
    let Some(index) = track.index.and_then(|i| u32::try_from(i).ok()) else { return Drawn::AsPlanned };
    if let Some(key) = crate::subtitles::read_already(file, item, index, ass).await {
        return Drawn::Read(key);
    }
    let reading = (item, index);
    if jobs.unread.lock().unwrap().contains(&reading) || !jobs.reading.lock().unwrap().insert(reading) {
        return Drawn::Late;
    }
    let guard = Reading { jobs: jobs.clone(), track: reading };
    let (ffmpeg, file) = (ffmpeg.to_owned(), file.to_owned());
    laravel::task::spawn(async move {
        let _reading = guard;
        let read = if ass { crate::subtitles::drawn(&ffmpeg, &file, item, index).await } else { crate::subtitles::track(&ffmpeg, &file, item, index, &[], "srt").await };
        if let Err(error) = read {
            tracing::warn!(%error, "drawn subtitles not read: the film plays without them");
            _reading.jobs.unread.lock().unwrap().insert(_reading.track);
        }
    });
    Drawn::Late
}
