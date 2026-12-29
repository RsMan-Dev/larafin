//! The video rate a device's transcode runs at: held while the ABR's new cap stays within a band of it.

use std::time::{Duration, Instant};

use crate::links::Links;

/// The band around a held video rate in which the ABR's new cap keeps it: a step up to 50 % more keeps the ffmpeg job, as
/// a small change of `-maxrate` barely changes the picture, while a restart costs seconds of segments.
const HOLD_UP: f64 = 1.5;
/// The band's floor: a cap below this share of the held rate takes at once, the link has dropped.
const HOLD_DOWN: f64 = 0.8;
/// A higher cap inside the band is taken once it has stood this long, so the picture still reaches the final rate.
const RATE_HOLD: Duration = Duration::from_secs(60);

/// Per device: the video rate its transcode is planned at, the picture size it runs at, and since when a higher cap inside
/// the band has stood (`held_rate`).
pub(crate) struct Held {
    rate: i64,
    size: (i64, i64),
    above: Option<Instant>,
}

impl Links {
    /// The video rate the device's transcode is planned at, for the ABR's new video cap `cap` and picture `size`: the rate it
    /// runs at while `held_rate` keeps it, recorded as held for the next segment.
    pub fn video_rate(&self, device: &str, cap: i64, size: (i64, i64)) -> i64 {
        self.video_rate_at(device, cap, size, true)
    }

    /// `video_rate` as a playlist GET reads it: the rate the segment would run at, nothing held.
    pub fn video_rate_peek(&self, device: &str, cap: i64, size: (i64, i64)) -> i64 {
        self.video_rate_at(device, cap, size, false)
    }

    fn video_rate_at(&self, device: &str, cap: i64, size: (i64, i64), settle: bool) -> i64 {
        let device = self.key(device);
        let mut held = self.held.lock().unwrap();
        let (rate, above) = held_rate(held.get(&device), cap, size, Instant::now());
        if settle {
            held.insert(device, Held { rate, size, above });
        }
        rate
    }
}

/// The video rate for the ABR's new video cap `cap` at picture `size`, at `now`: the held rate while the cap stays within the
/// band of it at the same size. A cap under the held rate is held too (a drop within the band is no drop the link needs); a
/// higher one is held until it has stood `RATE_HOLD`. Taken at once: a cap outside the band, or a size change, or nothing
/// held. Returns the rate, and since when a higher cap has stood (None when none does).
fn held_rate(held: Option<&Held>, cap: i64, size: (i64, i64), now: Instant) -> (i64, Option<Instant>) {
    let Some(held) = held else {
        return (cap, None);
    };
    let share = cap as f64 / held.rate as f64;
    if held.size != size || !(HOLD_DOWN..=HOLD_UP).contains(&share) {
        return (cap, None);
    }
    if cap <= held.rate {
        return (held.rate, None);
    }
    let since = held.above.unwrap_or(now);
    if now.duration_since(since) >= RATE_HOLD {
        (cap, None)
    } else {
        (held.rate, Some(since))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_video_rate_is_held_within_the_band_at_the_same_size() {
        let size = (1280, 720);
        let t0 = Instant::now();
        let held = Held { rate: 3_000_000, size, above: None };
        assert_eq!(held_rate(Some(&held), 3_200_000, size, t0), (3_000_000, Some(t0)), "within the band: held, its wait starts now");
        assert_eq!(held_rate(Some(&held), 2_500_000, size, t0), (3_000_000, None), "a lower cap in the band: held");
        assert_eq!(held_rate(Some(&held), 2_300_000, size, t0), (2_300_000, None), "below 0.8 times: taken at once");
        assert_eq!(held_rate(Some(&held), 4_600_000, size, t0), (4_600_000, None), "above 1.5 times: taken at once");
        assert_eq!(held_rate(Some(&held), 3_200_000, (1920, 1080), t0), (3_200_000, None), "a size change: taken");
        assert_eq!(held_rate(None, 3_200_000, size, t0), (3_200_000, None), "nothing held: taken");
    }

    #[test]
    fn a_higher_cap_in_the_band_is_taken_once_it_stood_a_minute() {
        let size = (1280, 720);
        let t0 = Instant::now();
        let held = Held { rate: 3_000_000, size, above: None };
        // 4.2 Mbit/s is in the band (1.4 times): held at first, its wait starts now.
        let (rate, above) = held_rate(Some(&held), 4_200_000, size, t0);
        assert_eq!((rate, above), (3_000_000, Some(t0)), "held while it is new");
        let waiting = Held { rate, size, above };
        let at = |secs| t0 + Duration::from_secs(secs);
        assert_eq!(held_rate(Some(&waiting), 4_200_000, size, at(59)), (3_000_000, Some(t0)), "59 s: still held");
        assert_eq!(held_rate(Some(&waiting), 4_200_000, size, at(60)), (4_200_000, None), "60 s: taken");
        // A drop within the band in between resets the wait: the higher cap starts it again.
        let (rate, above) = held_rate(Some(&waiting), 3_000_000, size, at(30));
        assert_eq!((rate, above), (3_000_000, None), "a cap back at the held rate resets the wait");
        let reset = Held { rate, size, above };
        assert_eq!(held_rate(Some(&reset), 4_200_000, size, at(70)), (3_000_000, Some(at(70))), "the wait starts again at 70 s");
    }

    #[test]
    fn a_peek_holds_nothing() {
        let links = Links::default();
        assert_eq!(links.video_rate_peek("test-video-rate-peek", 3_000_000, (1280, 720)), 3_000_000);
        assert!(links.held.lock().unwrap().is_empty());
    }
}
