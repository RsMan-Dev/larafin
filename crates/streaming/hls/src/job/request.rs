use std::ffi::OsString;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use laravel::process::Process;
use larafin_timing::Timing;

use super::made::{Files, Made};
use super::owner::Owner;
use super::run::{Job, WAIT};
use super::state::Jobs;
use super::watch::watch;
use crate::speed::{Climb, Rate};

/// Segment `n` of the stream `key`, written under `root` by a run that `command(files, from)` starts unless the
/// running one gets there.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn segment(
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
    let jobs = laravel::resolve::<Jobs>().await?;
    // Jellyfin empties its transcode folder on start: runs of a former process are gone.
    jobs.cleared
        .get_or_init(|| async { drop(tokio::fs::remove_dir_all(root).await) })
        .await;
    timing.mark("cleared");
    // One run per player: two players of one film (two tabs, two devices) restarted each other's run at every segment.
    let player = owner.session.as_deref().or(owner.device.as_deref()).unwrap_or_default();
    let key = &format!("{key}#{player}");
    let decided = larafin_turns::turn(&jobs.deciding, key.to_owned()).await;
    timing.mark("deciding");
    // The fMP4 header comes from a run started at the first segment.
    let from = n.max(0);
    // DynamicHlsController: a segment behind the encoder, or more than 24 seconds past it, restarts it.
    let gap = (24.0 / length).floor().max(1.0) as i64;
    let running = jobs.jobs.lock().unwrap().get(key).cloned();
    let mut job = match running {
        Some(job) if job.files.at(n).exists() => job,
        // The header is the same from any run of a plan: one started for it killed the run the player reads.
        Some(job) if n < 0 && job.ended().is_none() => job,
        // A finished copy still holds it, in its first segment, while the cache is written behind the answer.
        Some(job) if n < 0 && job.lagged && job.ended() == Some(None) && job.files.at(job.start).exists() => job,
        Some(job) if job.ended().is_none() && from >= job.start && from - job.written() <= gap => job,
        _ => {
            // KillTranscodingJobs: one encoding per playback session, the stream's former run included.
            let stale: Vec<(String, Arc<Job>)> = jobs
                .jobs
                .lock()
                .unwrap()
                .iter()
                .filter(|(k, job)| k.as_str() == key || owner.holds(&job.owner))
                .map(|(k, job)| (k.clone(), job.clone()))
                .collect();
            let stale_count = stale.len();
            // The new run does not wait for the old one's end, which took up to 16 s on a loaded server: the player would.
            for (k, job) in stale {
                jobs.forget(&k, &job);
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
            jobs.jobs.lock().unwrap().insert(key.to_owned(), job.clone());
            laravel::task::spawn(watch(jobs.clone(), key.to_owned(), job.clone(), length, throttle));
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
            Some(None) => match jobs
                .jobs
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
