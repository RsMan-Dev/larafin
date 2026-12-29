use std::collections::{HashMap, HashSet};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};

use laravel::container::singleton;
use laravel::str::Uuid;
use larafin_turns::Turns;

use super::owner::Owner;
use super::run::Job;
use crate::live::Runs;

/// The transcodes of this process, and the work on the files they read: one ffmpeg per stream and player, the turns that
/// decide each of them, the segments and probes being made, and the subtitles read from the films. A service, not statics: a
/// turn is dropped where no application context is, so it holds this through an `Arc`.
#[derive(Default)]
pub(crate) struct Jobs {
    /// The running ffmpeg of each stream and player.
    pub(crate) jobs: Mutex<HashMap<String, Arc<Job>>>,
    /// One request at a time decides whether the job of a stream goes on or restarts.
    pub(crate) deciding: Arc<Turns>,
    /// The keys of the files being made: one asking for a file under way waits for it instead of running ffmpeg again.
    pub(crate) making: Arc<Turns>,
    /// Set once the transcode folder is emptied: Jellyfin does it on start, so the runs of a former process are gone.
    pub(crate) cleared: tokio::sync::OnceCell<()>,
    /// The subtitles being read, by item and track: one reader each.
    pub(crate) reading: Mutex<HashSet<(Uuid, u32)>>,
    /// The tracks that could not be read, until the server restarts: the film plays without them.
    pub(crate) unread: Mutex<HashSet<(Uuid, u32)>>,
}

#[singleton]
async fn jobs() -> laravel::Result<Jobs> {
    Ok(Jobs::default())
}

impl Jobs {
    /// Drops `job` from the running ones unless a newer run of its stream took its place.
    pub(crate) fn forget(&self, key: &str, job: &Arc<Job>) {
        let mut jobs = self.jobs.lock().unwrap();
        if jobs.get(key).is_some_and(|j| Arc::ptr_eq(j, job)) {
            jobs.remove(key);
        }
    }

    /// Whether a run of `session` goes on, among the transcodes.
    fn running(&self, session: &str) -> bool {
        self.jobs.lock().unwrap().values().any(|job| job.owner.session.as_deref() == Some(session))
    }

    /// `PingTranscodingJob`: a ping or a progress report of `session` keeps its transcodes going.
    fn touch(&self, session: &str) {
        for job in self.jobs.lock().unwrap().values() {
            if job.owner.session.as_deref() == Some(session) {
                job.touch();
            }
        }
    }

    /// Whether a transcode of `session` encodes below real time: its playback falls behind for the encoder, not for the link.
    fn encoding_behind(&self, session: &str) -> bool {
        self.jobs.lock().unwrap().values().any(|job| {
            job.owner.session.as_deref() == Some(session)
                && !job.paused.load(Relaxed)
                && job.ended().is_none()
                && job.rate.lock().unwrap().speed(true).is_some_and(|speed| speed < 1.0)
        })
    }

    /// Ends the ffmpeg runs of `owner`.
    pub(crate) async fn stop_commands(&self, owner: &Owner) {
        let held: Vec<(String, Arc<Job>)> = self
            .jobs
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, job)| owner.holds(&job.owner))
            .map(|(k, job)| (k.clone(), job.clone()))
            .collect();
        for (key, job) in held {
            job.kill().await;
            self.forget(&key, &job);
        }
    }
}

/// Whether a run of the play session is going (`GetTranscodingJob`).
pub async fn active(session: &str) -> laravel::Result<bool> {
    let runs = laravel::resolve::<Runs>().await?;
    let jobs = laravel::resolve::<Jobs>().await?;
    Ok(runs.active(session) || jobs.running(session))
}

/// `PingTranscodingJob`: a ping or a progress report of `session` keeps its runs going.
pub async fn touch(session: &str) -> laravel::Result<()> {
    laravel::resolve::<Runs>().await?.touch(session);
    laravel::resolve::<Jobs>().await?.touch(session);
    Ok(())
}

/// Whether a run of `session` encodes below real time: its playback falls behind for the encoder, not for the link.
pub async fn encoding_behind(session: &str) -> laravel::Result<bool> {
    Ok(laravel::resolve::<Jobs>().await?.encoding_behind(session))
}
