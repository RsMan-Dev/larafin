use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicBool, AtomicI64};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use laravel::console::Signal;
use laravel::prelude::*;
use laravel::process::RunningProcess;

use super::made::Files;
use super::owner::Owner;
use crate::speed::{Climb, Rate};

/// `TranscodeManager`'s ping timeout for HLS.
pub(crate) const IDLE: Duration = Duration::from_secs(60);

/// How long a request waits for its segment while ffmpeg runs.
pub(crate) const WAIT: Duration = Duration::from_secs(120);

const SIGKILL: i32 = 9;

const SIGCONT: i32 = 18;

const SIGSTOP: i32 = 19;

pub(crate) struct Job {
    pub(crate) start: i64,
    pub(crate) files: Files,
    pub(crate) owner: Owner,
    /// ffmpeg writes a segment where it is named, so one is whole once the next exists or the run ended.
    pub(crate) lagged: bool,
    pub(crate) process: tokio::sync::Mutex<Option<RunningProcess>>,
    /// Once ffmpeg ended: its error output when it failed, none when it succeeded or was stopped.
    pub(crate) ended: Mutex<Option<Option<String>>>,
    pub(crate) written: AtomicI64,
    pub(crate) asked: AtomicI64,
    pub(crate) touched: Mutex<Instant>,
    pub(crate) paused: AtomicBool,
    /// The stream lightened when the run is below real time; none for a copy or a hardware encoder.
    pub(crate) climb: Option<Climb>,
    /// Read from the progress output of ffmpeg.
    pub(crate) rate: Arc<Mutex<Rate>>,
    /// Stopped for a lighter level: the requests that wait on it ask again.
    pub(crate) releveled: AtomicBool,
}

impl Job {
    pub(crate) fn ended(&self) -> Option<Option<String>> {
        self.ended.lock().unwrap().clone()
    }

    pub(crate) fn touch(&self) {
        *self.touched.lock().unwrap() = Instant::now();
    }

    /// Pauses or resumes ffmpeg, with the wall time it is paused left out of its speed.
    pub(crate) async fn set_paused(&self, paused: bool) {
        self.rate.lock().unwrap().pause(Instant::now(), paused);
        self.paused.store(paused, Relaxed);
        self.signal(if paused { SIGSTOP } else { SIGCONT }).await;
    }

    /// Stops a run below real time for a lighter level, when its speed says so: the segments it wrote stay readable,
    /// and the requests that wait on the others ask again (`Made::Relevel`). True when it stopped.
    pub(crate) async fn degrade(&self) -> bool {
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
        match crate::speed::degrade(climb, speed, after_header).await {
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

    pub(crate) async fn relevel(&self) {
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
    pub(crate) fn written(&self) -> i64 {
        let mut n = self.written.load(Relaxed);
        while self.files.at(n + 1).exists() {
            n += 1;
        }
        self.written.store(n, Relaxed);
        n - i64::from(self.lagged)
    }

    pub(crate) async fn signal(&self, number: i32) {
        if let Some(process) = &*self.process.lock().await {
            drop(process.signal(Signal::Unix(number)));
        }
    }

    /// Notes the end of ffmpeg once it ran out; the watch loop and a request waiting for the last segment both call it.
    pub(crate) async fn reap(&self) {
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

    pub(crate) async fn kill(&self) {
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
