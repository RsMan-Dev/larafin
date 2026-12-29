//! Direct play again: the link that carries a source's rate, and the rate a file plays as stored at.

use std::time::{Duration, Instant};

use crate::caps::FLOOR;
use crate::links::Links;
use crate::watch::Watch;

/// Whether a transcoded stream should go back to direct play: the link's `estimate` has carried the source's rate for
/// `again` (`Transcoding::direct_again`). The source rate is the file's 30 s peak when `started` was given it, else its average. Always false for
/// a direct stream, or one whose source rate is not known. A dip below resets the time.
pub(crate) fn check_direct(watch: &mut Watch, estimate: Option<f64>, now: Instant, again: Duration) -> bool {
    let Some(source) = watch.source else {
        return false;
    };
    if watch.direct {
        return false;
    }
    match estimate {
        Some(link) if link >= source as f64 => {
            let since = *watch.above_since.get_or_insert(now);
            now.duration_since(since) >= again
        }
        Some(_) => {
            watch.above_since = None;
            false
        }
        // Nothing fresh is known of the link (a paced player gives few samples): the time runs on, the next sample decides.
        None => false,
    }
}

impl Links {
    /// The device's stream is to start again as stored, when its link has carried the source's rate (`asked`): true once,
    /// and the device's cap is dropped, so the restarted playback is not capped. The restart settles like a restart does.
    pub fn back_to_direct(&self, device: &str) -> bool {
        let device = &self.key(device);
        let mut watches = self.watches.lock().unwrap();
        let Some(watch) = watches.get_mut(device) else {
            return false;
        };
        if !std::mem::take(&mut watch.back_direct) {
            return false;
        }
        self.caps.lock().unwrap().remove(device);
        watch.restart = true;
        true
    }

    /// The link's rate the device may play a file as stored at, bits per second: its measured link (the last sample, else the
    /// persisted average), at least `FLOOR`; None when it was never measured, so there is no limit: the file starts as stored,
    /// and a stall of it restarts it transcoded at its cap.
    pub async fn direct_max(&self, device: &str) -> Option<i64> {
        self.prepare(device).await;
        self.devices.estimate(&self.key(device)).map(|link| (link as i64).max(FLOOR))
    }

    /// The device's link is read before its first segment is decided, once per stream.
    pub async fn prepare(&self, device: &str) {
        self.seed_from_link(&self.key(device)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::watch::SETTLE;

    const AGAIN: Duration = Duration::from_secs(180);

    /// A transcoded watch of a source at `source` bits per second.
    fn transcoded(source: i64, now: Instant) -> Watch {
        let mut watch = Watch::new(Some(source), now, SETTLE);
        watch.source = Some(source);
        watch
    }

    #[test]
    fn a_link_below_the_source_rate_resets_the_direct_timer() {
        let t0 = Instant::now();
        let mut watch = transcoded(8_000_000, t0);
        assert!(!check_direct(&mut watch, Some(9_000_000.0), t0, AGAIN));
        assert!(watch.above_since.is_some());
        assert!(!check_direct(&mut watch, Some(7_999_999.0), t0 + Duration::from_secs(10), AGAIN));
        assert_eq!(watch.above_since, None);
        assert!(!check_direct(&mut watch, None, t0, AGAIN));
        assert_eq!(watch.above_since, None);
    }

    #[test]
    fn the_link_must_carry_the_source_rate_for_three_minutes() {
        let t0 = Instant::now();
        let mut watch = transcoded(8_000_000, t0);
        let above = Some(9_000_000.0);
        assert!(!check_direct(&mut watch, above, t0, AGAIN));
        assert!(!check_direct(&mut watch, above, t0 + Duration::from_secs(179), AGAIN));
        assert!(check_direct(&mut watch, above, t0 + Duration::from_secs(180), AGAIN));
    }

    #[test]
    fn a_dip_restarts_the_three_minutes() {
        let t0 = Instant::now();
        let at = |secs: u64| t0 + Duration::from_secs(secs);
        let mut watch = transcoded(8_000_000, t0);
        let above = Some(9_000_000.0);
        assert!(!check_direct(&mut watch, above, at(0), AGAIN));
        assert!(!check_direct(&mut watch, Some(1_000_000.0), at(100), AGAIN));
        assert!(!check_direct(&mut watch, above, at(120), AGAIN));
        assert!(!check_direct(&mut watch, above, at(299), AGAIN), "179 s since the link came back");
        assert!(check_direct(&mut watch, above, at(300), AGAIN));
    }

    #[test]
    fn a_direct_stream_never_goes_back() {
        let t0 = Instant::now();
        let mut watch = transcoded(8_000_000, t0);
        watch.direct = true;
        assert!(!check_direct(&mut watch, Some(9_000_000.0), t0, AGAIN));
        assert!(!check_direct(&mut watch, Some(9_000_000.0), t0 + Duration::from_secs(600), AGAIN));
    }

    #[test]
    fn the_return_to_direct_play_is_told_once() {
        let links = Links::default();
        links.started("test-direct-once", Some(8_000_000), Some(8_000_000), false);
        links.watches.lock().unwrap().get_mut("test-direct-once").unwrap().back_direct = true;
        assert!(links.back_to_direct("test-direct-once"));
        assert!(!links.back_to_direct("test-direct-once"), "told once");
    }

    #[test]
    fn a_device_never_played_is_not_sent_back_to_direct() {
        assert!(!Links::default().back_to_direct("test-direct-unknown"));
    }
}
