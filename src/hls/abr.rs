//! The adaptive bitrate's store: the per-device throughput window kept in the cache, read at a stream's start and written as
//! samples arrive. The controller is the `larafin_abr` crate, re-exported here.

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub use larafin_abr::*;

/// The prefix of the cache keys of the max each device asked for itself.
const MAX_KEY: &str = "abr.client_max.";
/// The prefix of the cache keys of the recent link estimate of each device.
const RECENT_KEY: &str = "abr.recent.";
/// The last real samples kept in a recent link estimate.
const RECENT_SAMPLES: usize = 3;
/// A recent estimate older than this, seconds, says nothing of the link now: the window's mean seeds the start instead.
const RECENT_MAX_AGE_S: i64 = 15 * 60;
/// The live window is written to the database store at most this often while a device plays: a restart loses at most this.
const WINDOW_SAVE_EVERY: Duration = Duration::from_secs(30);

/// When each device's window was last written to the database store.
static SAVED: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);

/// A device's recent link: its last few real samples, bit/s, and the wall-clock time (unix seconds) of the last one. Only real
/// samples are kept: a paced sample is a lower bound of the link, and would start a good link too low.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Recent {
    samples: VecDeque<f64>,
    at: i64,
}

impl Recent {
    /// Keeps `bps` as the latest real sample, taken at `at` (unix seconds).
    fn push(&mut self, bps: f64, at: i64) {
        self.samples.push_back(bps);
        while self.samples.len() > RECENT_SAMPLES {
            self.samples.pop_front();
        }
        self.at = at;
    }

    /// The harmonic mean of the kept samples, bit/s: the rate they carry the same bytes at, so one slow sample after fast ones
    /// brings it down at once. None while there is none.
    fn mean(&self) -> Option<f64> {
        (!self.samples.is_empty()).then(|| self.samples.len() as f64 / self.samples.iter().map(|bps| 1.0 / bps.max(1.0)).sum::<f64>())
    }
}

/// Each device's recent link, in memory: the one this process measured, which a restart reads from the database store.
static RECENT: LazyLock<Mutex<HashMap<String, Recent>>> = LazyLock::new(Default::default);

/// The seed of a stream, bit/s: the window's mean, or the recent estimate when that is lower and under `RECENT_MAX_AGE_S` old,
/// so a link that fell since the window was filled starts low. With no window mean, a fresh estimate seeds alone. `now` is
/// unix seconds.
pub(crate) fn seed_bps(window: Option<f64>, recent: Option<&Recent>, now: i64) -> Option<f64> {
    let fresh = recent.filter(|r| (0..RECENT_MAX_AGE_S).contains(&(now - r.at))).and_then(Recent::mean);
    match (window, fresh) {
        (Some(window), Some(fresh)) => Some(window.min(fresh)),
        (window, fresh) => window.or(fresh),
    }
}

/// The current wall-clock time, unix seconds.
fn now_unix() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// The cache key of `device`'s window in the database store.
fn key(device: &str) -> String {
    format!("{KEY}{device}")
}

/// The cache key of the max `device` asked for itself, in the database store.
fn max_key(device: &str) -> String {
    format!("{MAX_KEY}{device}")
}

/// The cache key of `device`'s live window, in the memory store.
fn live_key(device: &str) -> String {
    format!("{KEY}live.{device}")
}

/// The window `device` kept in the database store, if any. Its keys outlive a restart on `database`.
pub async fn load(device: &str) -> Option<Window> {
    match laravel::cache::get::<Window>(&key(device)).await {
        Ok(window) => window,
        Err(error) => {
            tracing::warn!(%error, device, "adaptive bitrate: the throughput window was not read");
            None
        }
    }
}

/// Writes `window` as `device`'s, in the database store, for `KEPT` days.
pub async fn write(device: &str, window: &Window) {
    if let Err(error) = laravel::cache::put(&key(device), window, Duration::from_secs(KEPT * 24 * 3600)).await {
        tracing::warn!(%error, device, "adaptive bitrate: the throughput window was not saved");
    }
}

/// The cache key of `device`'s recent link, in the database store.
fn recent_key(device: &str) -> String {
    format!("{RECENT_KEY}{device}")
}

/// The recent link `device` kept in the database store, if any.
async fn load_recent(device: &str) -> Option<Recent> {
    match laravel::cache::get::<Recent>(&recent_key(device)).await {
        Ok(recent) => recent,
        Err(error) => {
            tracing::warn!(%error, device, "adaptive bitrate: the recent link was not read");
            None
        }
    }
}

/// Writes `device`'s recent link from memory to the database store, for `KEPT` days. Nothing is written before a sample.
async fn write_recent(device: &str) {
    let recent = RECENT.lock().unwrap().get(device).cloned();
    let Some(recent) = recent else {
        return;
    };
    if let Err(error) = laravel::cache::put(&recent_key(device), &recent, Duration::from_secs(KEPT * 24 * 3600)).await {
        tracing::warn!(%error, device, "adaptive bitrate: the recent link was not saved");
    }
}

/// The max `device` asked for itself, as kept in the database store across a restart.
pub async fn load_max(device: &str) -> Option<i64> {
    match laravel::cache::get::<i64>(&max_key(device)).await {
        Ok(max) => max,
        Err(error) => {
            tracing::warn!(%error, device, "adaptive bitrate: the client max was not read");
            None
        }
    }
}

/// Writes `device`'s max to the database store for `KEPT` days, or forgets it when it asked for none.
pub async fn write_max(device: &str, max: Option<i64>) {
    let key = max_key(device);
    let result = match max {
        Some(max) => laravel::cache::put(&key, &max, Duration::from_secs(KEPT * 24 * 3600)).await.map(drop),
        None => laravel::cache::forget(&key).await.map(drop),
    };
    if let Err(error) = result {
        tracing::warn!(%error, device, "adaptive bitrate: the client max was not saved");
    }
}

/// The live window of `device`, in the memory store: the one the stream's samples are pushed to.
async fn live_get(device: &str) -> Option<Window> {
    laravel::cache::store("memory").ok()?.get::<Window>(&live_key(device)).await.ok().flatten()
}

async fn live_put(device: &str, window: &Window) {
    if let Ok(store) = laravel::cache::store("memory")
        && let Err(error) = store.put(&live_key(device), window, Duration::from_secs(KEPT * 24 * 3600)).await
    {
        tracing::warn!(%error, device, "adaptive bitrate: the live window was not kept");
    }
}

/// Whether `device`'s window is due for the database store: once per `WINDOW_SAVE_EVERY`. A due save is taken, so the next waits.
fn save_due(device: &str) -> bool {
    let mut saved = SAVED.lock().unwrap();
    let due = saved.get(device).is_none_or(|at| at.elapsed() >= WINDOW_SAVE_EVERY);
    if due {
        saved.insert(device.to_owned(), Instant::now());
    }
    due
}

/// Records a sample in `device`'s live window, and writes the window and the recent link to the database store when it is due.
/// The crate's own count of deliveries (`Delivered::persist`) is not used: it could write more often than `WINDOW_SAVE_EVERY`.
/// `Delivered` is only ever a real sample: the crate returns none for a paced request.
pub async fn record(device: &str, delivered: Delivered) {
    let mut window = live_get(device).await.unwrap_or_default();
    window.push(delivered.bps);
    live_put(device, &window).await;
    RECENT.lock().unwrap().entry(device.to_owned()).or_default().push(delivered.bps, now_unix());
    if save_due(device) {
        write(device, &window).await;
        write_recent(device).await;
    }
}

/// Reads the window for `device`'s stream once: the live window of this process when there is one, else the database store's.
/// Its mean, over the recent link when that is lower and fresh (`seed_bps`), seeds the start. The window becomes the live one.
pub async fn prepare(device: &str) {
    if !larafin_abr::needs_window(device) {
        return;
    }
    let window = match live_get(device).await {
        Some(window) => window,
        None => load(device).await.unwrap_or_default(),
    };
    live_put(device, &window).await;
    let in_memory = RECENT.lock().unwrap().get(device).cloned();
    let recent = match in_memory {
        Some(recent) => Some(recent),
        None => load_recent(device).await,
    };
    larafin_abr::seed(device, seed_bps(window.mean(), recent.as_ref(), now_unix()));
}

/// The device stopped playing: its live window and recent link are written to the database store, if a sample was measured.
pub fn stop(device: &str) {
    if larafin_abr::serving().end(device) {
        // In the caller's application context, which the cache needs.
        let owned = device.to_owned();
        if let Err(error) = laravel::task::background(async move {
            let window = live_get(&owned).await.unwrap_or_default();
            write(&owned, &window).await;
            write_recent(&owned).await;
            Ok(())
        }) {
            tracing::warn!(%error, device, "adaptive bitrate: the throughput window was not saved");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A recent estimate of `bps` taken `age` seconds before `now`.
    fn recent(bps: f64, age: i64, now: i64) -> Recent {
        let mut r = Recent::default();
        r.push(bps, now - age);
        r
    }

    const NOW: i64 = 1_800_000_000;
    const MBIT: f64 = 1e6;

    #[test]
    fn a_fresh_low_recent_estimate_lowers_the_seed() {
        // The window's 3.9 Mbit/s was filled before the link fell to 1.0 Mbit/s, a minute ago.
        let r = recent(1.0 * MBIT, 60, NOW);
        assert_eq!(seed_bps(Some(3.9 * MBIT), Some(&r), NOW), Some(1.0 * MBIT));
    }

    #[test]
    fn a_fresh_high_recent_estimate_keeps_the_window() {
        let r = recent(5.0 * MBIT, 60, NOW);
        assert_eq!(seed_bps(Some(3.9 * MBIT), Some(&r), NOW), Some(3.9 * MBIT));
    }

    #[test]
    fn a_stale_recent_estimate_is_not_used() {
        // Sixteen minutes old: the window's mean seeds, even though the recent estimate is lower.
        let r = recent(1.0 * MBIT, 16 * 60, NOW);
        assert_eq!(seed_bps(Some(3.9 * MBIT), Some(&r), NOW), Some(3.9 * MBIT));
        // Under fifteen minutes is fresh: the edge is at fifteen.
        let r = recent(1.0 * MBIT, 14 * 60 + 59, NOW);
        assert_eq!(seed_bps(Some(3.9 * MBIT), Some(&r), NOW), Some(1.0 * MBIT));
    }

    #[test]
    fn a_fresh_recent_estimate_seeds_alone_without_a_window() {
        let r = recent(1.5 * MBIT, 60, NOW);
        assert_eq!(seed_bps(None, Some(&r), NOW), Some(1.5 * MBIT));
    }

    #[test]
    fn no_estimate_seeds_nothing() {
        assert_eq!(seed_bps(None, None, NOW), None);
        let empty = Recent::default();
        assert_eq!(seed_bps(None, Some(&empty), NOW), None, "an empty recent estimate is none");
        assert_eq!(seed_bps(Some(3.9 * MBIT), None, NOW), Some(3.9 * MBIT));
    }

    #[test]
    fn the_recent_estimate_keeps_the_last_five_real_samples() {
        let mut r = Recent::default();
        for k in 0..8 {
            r.push((k as f64) * MBIT, NOW + k);
        }
        assert_eq!(r.samples.len(), RECENT_SAMPLES);
        assert_eq!(r.samples.front().copied(), Some(3.0 * MBIT), "the oldest of the last five is kept first");
        assert_eq!(r.mean(), Some(5.0 * MBIT), "the mean of 3..7 Mbit/s");
        assert_eq!(r.at, NOW + 7);
    }
}
