//! What the adaptive bitrate keeps of a device between two playbacks: its last link samples, nothing else. One small value in
//! the cache store, so that a playback started again, or a server restarted, does not start at a rate the link just refused.
//! The controller is the `larafin_abr` crate, re-exported here.

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

pub use larafin_abr::*;

/// The prefix of the cache keys of each device's link.
const LINK_KEY: &str = "abr.link.";
/// The samples kept: the last 100 segments, what an old measure is averaged over (one stored value per device).
const SAMPLES: usize = 100;
/// The last samples a fresh link is read on: a link that just fell must show at once.
const FRESH_SAMPLES: usize = 3;
/// How long the last samples alone speak for the link, seconds; past that, all of them do.
const FRESH_S: i64 = 15 * 60;
/// The link is saved at most this often while a device plays: a restart loses at most this.
const SAVE_EVERY: Duration = Duration::from_secs(30);

/// A device's link: its last real samples, bit/s, and the time (unix seconds) of the last one. A paced sample is only a lower
/// bound, and the crate reports none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Link {
    samples: VecDeque<f64>,
    at: i64,
}

impl Link {
    fn push(&mut self, bps: f64, at: i64) {
        self.samples.push_back(bps);
        while self.samples.len() > SAMPLES {
            self.samples.pop_front();
        }
        self.at = at;
    }

    /// The rate a playback starting at `now` can count on, bit/s: the harmonic mean, the rate the same bytes take that long at,
    /// so one slow sample after fast ones brings it down. Over the last samples while they are fresh, else over all.
    fn seed(&self, now: i64) -> Option<f64> {
        let kept = if now - self.at < FRESH_S { FRESH_SAMPLES } else { SAMPLES };
        let last = self.samples.iter().rev().take(kept);
        let count = last.len();
        (count > 0).then(|| count as f64 / last.map(|bps| 1.0 / bps.max(1.0)).sum::<f64>())
    }
}

/// A device's link in this process, and when it was last saved.
type SavedLink = (Link, Option<Instant>);

/// Each device's link in this process, and when it was last saved.
static LINKS: LazyLock<Mutex<HashMap<String, SavedLink>>> = LazyLock::new(Default::default);

fn now_unix() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn key(device: &str) -> String {
    format!("{LINK_KEY}{device}")
}

async fn save(device: &str) {
    let Some(link) = LINKS.lock().unwrap().get(device).map(|(link, _)| link.clone()) else {
        return;
    };
    if let Err(error) = laravel::cache::put(&key(device), &link, Duration::from_secs(KEPT * 24 * 3600)).await {
        tracing::warn!(%error, device, "adaptive bitrate: the link was not saved");
    }
}

/// Keeps a real sample of `bps`, and saves the link when it is due.
pub async fn record(device: &str, bps: f64) {
    let due = {
        let mut links = LINKS.lock().unwrap();
        let (link, saved) = links.entry(device.to_owned()).or_default();
        link.push(bps, now_unix());
        let due = saved.is_none_or(|at| at.elapsed() >= SAVE_EVERY);
        if due {
            *saved = Some(Instant::now());
        }
        due
    };
    if due {
        save(device).await;
    }
}

/// Seeds `device`'s stream with its link, once per stream: this process's, else the saved one.
pub async fn prepare(device: &str) {
    if !larafin_abr::needs_window(device) {
        return;
    }
    let known = LINKS.lock().unwrap().contains_key(device);
    if !known {
        match laravel::cache::get::<Link>(&key(device)).await {
            Ok(Some(link)) => {
                LINKS.lock().unwrap().entry(device.to_owned()).or_insert((link, None));
            }
            Ok(None) => {}
            Err(error) => tracing::warn!(%error, device, "adaptive bitrate: the link was not read"),
        }
    }
    let seed = LINKS.lock().unwrap().get(device).and_then(|(link, _)| link.seed(now_unix()));
    larafin_abr::seed(device, seed);
}

/// The device stopped playing: its link is saved, if a sample was measured.
pub fn stop(device: &str) {
    if larafin_abr::end(device) {
        // In the caller's application context, which the cache needs.
        let owned = device.to_owned();
        if let Err(error) = laravel::task::background(async move {
            save(&owned).await;
            Ok(())
        }) {
            tracing::warn!(%error, device, "adaptive bitrate: the link was not saved");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn link(samples: &[f64], age: i64) -> Link {
        let mut link = Link::default();
        samples.iter().for_each(|bps| link.push(*bps, NOW - age));
        link
    }

    #[test]
    fn a_slow_sample_after_fast_ones_lowers_a_fresh_start() {
        let seed = link(&[24e6, 24e6, 24e6, 24e6, 0.64e6], 60).seed(NOW).unwrap();
        assert!((1.7e6..2.0e6).contains(&seed), "{seed}");
    }

    #[test]
    fn an_old_link_is_read_on_all_its_samples() {
        let samples = [&[8e6; 97][..], &[1e6; 3][..]].concat();
        assert_eq!(samples.len(), SAMPLES);
        assert!(link(&samples, 60).seed(NOW).unwrap() < 1.1e6);
        assert!(link(&samples, 3600).seed(NOW).unwrap() > 3.5e6);
    }

    #[test]
    fn nothing_measured_seeds_nothing() {
        assert_eq!(Link::default().seed(NOW), None);
    }
}
