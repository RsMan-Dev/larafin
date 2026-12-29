//! One ffmpeg per transcoded stream, as Jellyfin's `TranscodeManager`: it writes the segments ahead of the player into
//! the segment cache, is restarted for a segment behind it or too far ahead, paused when far ahead if throttling is
//! on, and stopped by the player, by its playback session ending, or after a minute without a request.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use larafin_timing::Timing;
use laravel::console::Signal;
use laravel::prelude::*;
use laravel::process::{Process, RunningProcess};

use super::speed::{self, Climb, Rate};

/// `TranscodeManager`'s ping timeout for HLS.
const IDLE: Duration = Duration::from_secs(60);
/// How long a request waits for its segment while ffmpeg runs.
const WAIT: Duration = Duration::from_secs(120);
const SIGKILL: i32 = 9;
const SIGCONT: i32 = 18;
const SIGSTOP: i32 = 19;

/// Who plays a stream: `KillTranscodingJobs` stops by these.
#[derive(Clone, Debug, Default)]
pub struct Owner {
    pub device: Option<String>,
    pub session: Option<String>,
}

impl Owner {
    /// Jellyfin's match, ignoring case: the play session when one is named, else the device.
    pub(super) fn holds(&self, job: &Owner) -> bool {
        let same = |a: &Option<String>, b: &Option<String>| matches!((a, b), (Some(a), Some(b)) if a.eq_ignore_ascii_case(b));
        match &self.session {
            Some(_) => same(&job.session, &self.session),
            None => same(&job.device, &self.device),
        }
    }
}

/// Where a job writes segment `n`: `{dir}/{n}.{ext}`, -1 the fMP4 header.
#[derive(Clone, Debug)]
pub struct Files {
    pub dir: PathBuf,
    pub ext: &'static str,
}

impl Files {
    pub fn at(&self, n: i64) -> PathBuf {
        self.dir.join(format!("{n}.{}", self.ext))
    }
}

/// What a request for a segment got.
#[derive(Debug)]
pub enum Made {
    Segment(Vec<u8>),
    /// ffmpeg ended without it, with its error output, or took too long.
    Failed(String),
    /// Its run was stopped: the player seeked or left.
    Stopped,
    /// Its run was stopped for a lighter level: ask again, the level is in the cache.
    Relevel,
    /// A segment of the encoder without restarts, and the cache folder of the setting it was made with.
    Stored(Vec<u8>, String),
}

struct Job {
    start: i64,
    files: Files,
    owner: Owner,
    /// ffmpeg writes a segment where it is named, so one is whole once the next exists or the run ended.
    lagged: bool,
    process: tokio::sync::Mutex<Option<RunningProcess>>,
    /// Once ffmpeg ended: its error output when it failed, none when it succeeded or was stopped.
    ended: Mutex<Option<Option<String>>>,
    written: AtomicI64,
    asked: AtomicI64,
    touched: Mutex<Instant>,
    paused: AtomicBool,
    /// The stream lightened when the run is below real time; none for a copy or a hardware encoder.
    climb: Option<Climb>,
    /// Read from the progress output of ffmpeg.
    rate: Arc<Mutex<Rate>>,
    /// Stopped for a lighter level: the requests that wait on it ask again.
    releveled: AtomicBool,
}

impl Job {
    fn ended(&self) -> Option<Option<String>> {
        self.ended.lock().unwrap().clone()
    }

    fn touch(&self) {
        *self.touched.lock().unwrap() = Instant::now();
    }

    /// Pauses or resumes ffmpeg, with the wall time it is paused left out of its speed.
    async fn set_paused(&self, paused: bool) {
        self.rate.lock().unwrap().pause(Instant::now(), paused);
        self.paused.store(paused, Relaxed);
        self.signal(if paused { SIGSTOP } else { SIGCONT }).await;
    }

    /// Stops a run below real time for a lighter level, when its speed says so: the segments it wrote stay readable,
    /// and the requests that wait on the others ask again (`Made::Relevel`). True when it stopped.
    async fn degrade(&self) -> bool {
        let Some(climb) = &self.climb else {
            return false;
        };
        if self.paused.load(Relaxed) || self.ended().is_some() {
            return false;
        }
        // In fMP4 a run from a segment ≥ 0 follows a header the player already holds, even before its first segment.
        let after_header = (climb.fmp4 && self.start >= 0) || self.written() >= self.start;
        let Some(speed) = self.rate.lock().unwrap().speed(after_header) else {
            return false;
        };
        match speed::degrade(climb, speed, after_header).await {
            Ok(true) => {
                self.relevel().await;
                true
            }
            Ok(false) => false,
            Err(error) => {
                tracing::warn!(error = %error, "speed level not saved");
                false
            }
        }
    }

    async fn relevel(&self) {
        self.releveled.store(true, Relaxed);
        if let Some(process) = self.process.lock().await.take() {
            // A paused ffmpeg must run again to handle the stop.
            drop(process.signal(Signal::Unix(SIGCONT)));
            drop(process.stop(2.seconds()).await);
        }
        self.ended.lock().unwrap().get_or_insert(None);
        // The folder stays for the requests that still read its segments, then goes.
        let dir = self.files.dir.clone();
        laravel::task::spawn(async move {
            tokio::time::sleep(WAIT).await;
            drop(tokio::fs::remove_dir_all(dir).await);
        });
    }

    /// The last whole segment on disk, probed on from the last one seen; ffmpeg's `temp_file` names a segment once whole.
    fn written(&self) -> i64 {
        let mut n = self.written.load(Relaxed);
        while self.files.at(n + 1).exists() {
            n += 1;
        }
        self.written.store(n, Relaxed);
        n - i64::from(self.lagged)
    }

    async fn signal(&self, number: i32) {
        if let Some(process) = &*self.process.lock().await {
            drop(process.signal(Signal::Unix(number)));
        }
    }

    /// Notes the end of ffmpeg once it ran out; the watch loop and a request waiting for the last segment both call it.
    async fn reap(&self) {
        let mut process = self.process.lock().await;
        match process.take() {
            None => {}
            Some(running) if !running.running() => {
                let error = match running.wait().await {
                    Ok(result) if result.failed() => Some(result.error_output().into_owned()),
                    Ok(_) => None,
                    Err(error) => Some(error.to_string()),
                };
                self.ended.lock().unwrap().get_or_insert(error);
            }
            Some(running) => *process = Some(running),
        }
    }

    async fn kill(&self) {
        if let Some(process) = self.process.lock().await.take() {
            // Its segments go with it: nothing to finish, and a paused ffmpeg dies at once too.
            drop(process.signal(Signal::Unix(SIGKILL)));
            drop(process.stop(2.seconds()).await);
        }
        // The folder goes first: a half-written last segment must not be read as whole.
        drop(tokio::fs::remove_dir_all(&self.files.dir).await);
        self.ended.lock().unwrap().get_or_insert(None);
    }
}

static JOBS: LazyLock<Mutex<HashMap<String, Arc<Job>>>> = LazyLock::new(Default::default);
/// One request at a time decides whether the job of a stream goes on or restarts.
static DECIDING: LazyLock<larafin_turns::Turns> = LazyLock::new(Default::default);

/// Segment `n` of the stream `key`, written under `root` by a run that `command(files, from)` starts unless the
/// running one gets there.
#[allow(clippy::too_many_arguments)]
pub async fn segment(
    root: &Path,
    key: &str,
    ext: &'static str,
    lagged: bool,
    owner: Owner,
    n: i64,
    length: f64,
    throttle: Option<f64>,
    climb: Option<Climb>,
    timing: &mut Timing,
    command: impl FnOnce(&Files, i64) -> laravel::Result<Vec<OsString>>,
) -> laravel::Result<Made> {
    // Jellyfin empties its transcode folder on start: runs of a former process are gone.
    static CLEARED: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();
    CLEARED
        .get_or_init(|| async { drop(tokio::fs::remove_dir_all(root).await) })
        .await;
    timing.mark("cleared");
    // One run per player: two players of one film (two tabs, two devices) restarted each other's run at every segment.
    let player = owner.session.as_deref().or(owner.device.as_deref()).unwrap_or_default();
    let key = &format!("{key}#{player}");
    let decided = larafin_turns::turn(&DECIDING, key.to_owned()).await;
    timing.mark("deciding");
    // The fMP4 header comes from a run started at the first segment.
    let from = n.max(0);
    // DynamicHlsController: a segment behind the encoder, or more than 24 seconds past it, restarts it.
    let gap = (24.0 / length).floor().max(1.0) as i64;
    let running = JOBS.lock().unwrap().get(key).cloned();
    let mut job = match running {
        Some(job) if job.files.at(n).exists() => job,
        // The header is the same from any run of a plan: one started for it killed the run the player reads.
        Some(job) if n < 0 && job.ended().is_none() => job,
        // A finished copy still holds it, in its first segment, while the cache is written behind the answer.
        Some(job) if n < 0 && job.lagged && job.ended() == Some(None) && job.files.at(job.start).exists() => job,
        Some(job) if job.ended().is_none() && from >= job.start && from - job.written() <= gap => job,
        _ => {
            // KillTranscodingJobs: one encoding per playback session, the stream's former run included.
            let stale: Vec<(String, Arc<Job>)> = JOBS
                .lock()
                .unwrap()
                .iter()
                .filter(|(k, job)| k.as_str() == key || owner.holds(&job.owner))
                .map(|(k, job)| (k.clone(), job.clone()))
                .collect();
            let stale_count = stale.len();
            // The new run does not wait for the old one's end, which took up to 16 s on a loaded server: the player would.
            for (k, job) in stale {
                forget(&k, &job);
                laravel::task::spawn(async move { job.kill().await });
            }
            timing.mark("kill_stale");
            let files = Files {
                dir: root.join(laravel::str::uuid().simple().to_string()),
                ext,
            };
            tokio::fs::create_dir_all(&files.dir).await?;
            timing.mark("mkdir");
            // The progress output is read as it comes (`quietly` keeps none of it, the chunks queue is dropped) and fed to the rate.
            let rate = Arc::new(Mutex::new(Rate::new(Instant::now())));
            let feed = rate.clone();
            let started = command(&files, from).and_then(|args| {
                Process::new(args)
                    .forever()
                    .quietly()
                    .on_output(move |output| feed.lock().unwrap().feed(Instant::now(), &output.text()))
                    .start()
            });
            let process = match started {
                Ok(mut process) => {
                    drop(process.chunks());
                    process
                }
                Err(e) => {
                    drop(tokio::fs::remove_dir_all(&files.dir).await);
                    return Err(e);
                }
            };
            let job = Arc::new(Job {
                start: from,
                files,
                owner,
                lagged,
                process: tokio::sync::Mutex::new(Some(process)),
                ended: Mutex::default(),
                written: AtomicI64::new(from - 1),
                asked: AtomicI64::new(from),
                touched: Mutex::new(Instant::now()),
                paused: AtomicBool::new(false),
                climb,
                rate,
                releveled: AtomicBool::new(false),
            });
            tracing::info!(segment = n, running = stale_count, "ffmpeg started for a stream");
            JOBS.lock().unwrap().insert(key.to_owned(), job.clone());
            laravel::task::spawn(watch(key.to_owned(), job.clone(), length, throttle));
            timing.mark("spawn");
            job
        }
    };
    drop(decided);
    job.asked.store(from, Relaxed);
    if job.paused.load(Relaxed) {
        job.set_paused(false).await;
    }
    timing.mark("run_ready");
    let since = Instant::now();
    loop {
        job.touch();
        // A copied run's last segment is whole once ffmpeg ended: noticed here, not at the next tick of the watch loop.
        if job.lagged && job.ended().is_none() {
            job.reap().await;
        }
        let ended = job.ended();
        // The header of a copied run is the head of its first segment; a transcoded run writes it as segment -1.
        let at = if n < 0 && job.lagged { job.start } else { n };
        // `temp_file` does not cover the fMP4 header: ffmpeg creates it empty and fills it with the first segment.
        let whole = if n < 0 && !job.lagged {
            tokio::fs::try_exists(job.files.at(job.start)).await.unwrap_or(false)
        } else if job.lagged {
            matches!(ended, Some(None)) || tokio::fs::try_exists(job.files.at(at + 1)).await.unwrap_or(false)
        } else {
            true
        };
        if whole && let Ok(bytes) = tokio::fs::read(job.files.at(at)).await {
            if since.elapsed() > Duration::from_millis(500) {
                // What a slow segment lacked: an encoder ahead of the player (`ahead` >= 1) answers at once.
                let (start, ahead, paused) = (job.start, job.written() - n, job.paused.load(Relaxed));
                tracing::warn!(
                    segment = n,
                    start,
                    ahead,
                    paused,
                    waited_ms = since.elapsed().as_millis() as u64,
                    "slow segment"
                );
            }
            timing.mark("segment_wait");
            return Ok(Made::Segment(bytes));
        }
        match ended {
            Some(Some(error)) => {
                timing.mark("segment_wait");
                return Ok(Made::Failed(error));
            }
            Some(None) if job.releveled.load(Relaxed) => {
                timing.mark("segment_wait");
                return Ok(Made::Relevel);
            }
            // Restarted for a later segment: the header comes from the run that took its place.
            Some(None) => match JOBS
                .lock()
                .unwrap()
                .get(key)
                .filter(|next| n < 0 && !Arc::ptr_eq(next, &job))
            {
                Some(next) => job = next.clone(),
                None => {
                    timing.mark("segment_wait");
                    return Ok(Made::Stopped);
                }
            },
            None if since.elapsed() > WAIT => {
                timing.mark("segment_wait");
                return Ok(Made::Failed(format!("no segment {n} after {} s", WAIT.as_secs())));
            }
            None => {}
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Keeps a job and its segments until a minute passes without a request, pausing ffmpeg when throttled.
async fn watch(key: String, job: Arc<Job>, length: f64, throttle: Option<f64>) {
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if !JOBS.lock().unwrap().get(&key).is_some_and(|j| Arc::ptr_eq(j, &job)) {
            // Stopped by a seek or by the player.
            return;
        }
        job.reap().await;
        if job.touched.lock().unwrap().elapsed() > IDLE {
            job.kill().await;
            break;
        }
        // TranscodingThrottler: paused while the encoded part runs `delay` seconds past the asked one.
        if let Some(delay) = throttle {
            let ahead = (job.written() - job.asked.load(Relaxed)) as f64 * length;
            let pause = ahead >= delay;
            if pause != job.paused.load(Relaxed) {
                job.set_paused(pause).await;
            }
        }
        if job.degrade().await {
            break;
        }
    }
    forget(&key, &job);
}

/// Drops `job` from the running ones unless a newer run of its stream took its place.
fn forget(key: &str, job: &Arc<Job>) {
    let mut jobs = JOBS.lock().unwrap();
    if jobs.get(key).is_some_and(|j| Arc::ptr_eq(j, job)) {
        jobs.remove(key);
    }
}

/// `DELETE /Videos/ActiveEncodings`, and a playback stopped: ends the runs of `owner`.
pub async fn stop(owner: &Owner) {
    super::live::stop(owner);
    stop_commands(owner).await;
}

/// Ends the ffmpeg runs of `owner`.
pub(super) async fn stop_commands(owner: &Owner) {
    let held: Vec<(String, Arc<Job>)> = JOBS
        .lock()
        .unwrap()
        .iter()
        .filter(|(_, job)| owner.holds(&job.owner))
        .map(|(k, job)| (k.clone(), job.clone()))
        .collect();
    for (key, job) in held {
        job.kill().await;
        forget(&key, &job);
    }
}

/// Whether a run of the play session is going (`GetTranscodingJob`).
pub fn active(session: &str) -> bool {
    super::live::active(session) || JOBS.lock().unwrap().values().any(|job| job.owner.session.as_deref() == Some(session))
}

/// `PingTranscodingJob`: a ping or a progress report of `session` keeps its runs going.
pub fn touch(session: &str) {
    super::live::touch(session);
    for job in JOBS.lock().unwrap().values() {
        if job.owner.session.as_deref() == Some(session) {
            job.touch();
        }
    }
}

/// Whether a run of `session` encodes below real time: its playback falls behind for the encoder, not for the link.
pub fn encoding_behind(session: &str) -> bool {
    JOBS.lock().unwrap().values().any(|job| {
        job.owner.session.as_deref() == Some(session)
            && !job.paused.load(Relaxed)
            && job.ended().is_none()
            && job.rate.lock().unwrap().speed(true).is_some_and(|speed| speed < 1.0)
    })
}

#[cfg(test)]
mod tests {
    use super::Owner;

    #[test]
    fn a_session_holds_its_runs_else_the_device() {
        let job = Owner {
            device: Some("tv".into()),
            session: Some("a".into()),
        };
        assert!(
            Owner {
                device: None,
                session: Some("a".into())
            }
            .holds(&job)
        );
        assert!(
            !Owner {
                device: Some("tv".into()),
                session: Some("b".into())
            }
            .holds(&job)
        );
        assert!(
            Owner {
                device: Some("tv".into()),
                session: None
            }
            .holds(&job)
        );
        assert!(!Owner::default().holds(&job));
    }
}
