//! The caps on a device's streams: the stall cap, and the rate its streams are limited to.

use std::time::Duration;

use crate::links::Links;

/// The share of the measured rate a stream may take: the 30 % left absorb the link's swings.
pub(crate) const MARGIN: f64 = 1.3;

/// How long a cap holds without a new stall: the link may have been a passing slowdown.
pub(crate) const HOLD: Duration = Duration::from_secs(3 * 3600);

/// Never below this: a stream stays watchable, if blurred.
pub(crate) const FLOOR: i64 = 700_000;

/// A playback that did not move at all says its link is slower than the stream, not by how much: this share is assumed.
pub(crate) const UNKNOWN_SHARE: f64 = 0.3;

impl Links {
    /// The device's cap, in bits per second, while it holds.
    pub fn cap(&self, device: &str) -> Option<i64> {
        let device = &self.key(device);
        let mut caps = self.caps.lock().unwrap();
        match caps.get(device) {
            Some(&(bps, at)) if at.elapsed() < HOLD => Some(bps),
            Some(_) => {
                caps.remove(device);
                None
            }
            None => None,
        }
    }

    /// `max` lowered to the device's cap, when it has one.
    pub fn capped(&self, device: &str, max: Option<i64>) -> Option<i64> {
        match (self.cap(device), max) {
            (Some(cap), Some(max)) => Some(cap.min(max)),
            (cap, max) => cap.or(max),
        }
    }

    /// The rate the device's streams are capped to, bits per second: the rung the ABR holds, else the stall cap. The rung
    /// starts at the stall cap and supersedes it, so it may climb above the cap once the link carries it.
    pub fn limit(&self, device: &str) -> Option<i64> {
        let device = &self.key(device);
        self.devices.limit(device).or_else(|| self.cap(device))
    }

    /// The rung the ABR holds for the device, bits per second; None before its first decision.
    pub fn rung(&self, device: &str) -> Option<i64> {
        self.devices.limit(&self.key(device))
    }
}

/// What came through (`rate` times the share played; an assumed share when nothing moved), less the margin.
pub(crate) fn cap_for(rate: i64, share: f64) -> i64 {
    let came = rate as f64 * share.max(UNKNOWN_SHARE);
    ((came / MARGIN) as i64).max(FLOOR)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    #[test]
    fn the_cap_keeps_a_30_percent_margin() {
        // 16 Mbit/s played at 0.65 of real time: about 10.4 Mbit/s came through, 8 Mbit/s are left with the margin.
        assert_eq!(cap_for(16_000_000, 0.65), 8_000_000);
        // Nothing moved: a third of the stream is assumed.
        assert_eq!(cap_for(16_000_000, 0.0), (16_000_000.0 * 0.3 / 1.3) as i64);
        assert_eq!(cap_for(1_000_000, 0.1), FLOOR);
    }

    #[test]
    fn a_cap_within_its_hold_is_returned() {
        let links = Links::default();
        links.caps.lock().unwrap().insert("test-cap-held".to_owned(), (5_000_000, Instant::now()));
        assert_eq!(links.cap("test-cap-held"), Some(5_000_000));
    }

    #[test]
    fn an_expired_cap_is_dropped() {
        let links = Links::default();
        let expired = Instant::now().checked_sub(HOLD + Duration::from_secs(1)).unwrap();
        links.caps.lock().unwrap().insert("test-cap-expired".to_owned(), (5_000_000, expired));
        assert_eq!(links.cap("test-cap-expired"), None);
        assert!(links.caps.lock().unwrap().is_empty());
    }

    #[test]
    fn a_limit_is_the_stall_cap_before_any_rung() {
        let links = Links::default();
        links.caps.lock().unwrap().insert("test-limit-cap".to_owned(), (5_000_000, Instant::now()));
        assert_eq!(links.limit("test-limit-cap"), Some(5_000_000));
        assert_eq!(links.rung("test-limit-cap"), None);
    }
}
