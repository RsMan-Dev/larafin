//! The cuts of a device's segments on the file's timeline, as the device asked them.

use crate::links::Links;

/// The segments last asked per device, by index: their cut on the file's timeline (start, end), seconds. A client picks its
/// segment length (Android TV asks 10 s, stretched to whole frames) and a resume cuts irregular ones, so the ABR is given
/// these rather than `index × SEGMENT_SECONDS`.
pub(crate) type Cuts = std::collections::BTreeMap<i64, (f64, f64)>;

/// Cuts kept per device: well past a player's buffer.
const CUTS_KEPT: usize = 64;

impl Links {
    /// Segment `index`, `start..end` (seconds on the file's timeline), is asked from the device: the reserve is measured to its
    /// end, and its cut is kept for its delivery (`delivered`) and the next request's segment length (`asked`).
    pub fn requested(&self, device: &str, index: i64, start: f64, end: f64) {
        let device = &self.key(device);
        {
            let mut cuts = self.cuts.lock().unwrap();
            let kept = cuts.entry(device.clone()).or_default();
            kept.insert(index, (start, end));
            while kept.len() > CUTS_KEPT {
                kept.pop_first();
            }
        }
        self.devices.requested(device, start, end);
    }

    /// The cut of segment `index` the device asked, if kept.
    pub(crate) fn cut_of(&self, device: &str, index: i64) -> Option<(f64, f64)> {
        self.cuts.lock().unwrap().get(device)?.get(&index).copied()
    }

    /// The segment length the device plays, seconds: the last cut it asked (the one before `index`), else the default.
    pub(crate) fn segment_length(&self, device: &str, index: i64) -> f64 {
        self.cuts
            .lock()
            .unwrap()
            .get(device)
            .and_then(|kept| kept.range(..index).next_back().or_else(|| kept.last_key_value()).map(|(_, c)| *c))
            .map(|(start, end)| end - start)
            .filter(|length| *length > 0.0)
            .unwrap_or(larafin_abr::SEGMENT_SECONDS as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Android TV asks 10 s segments, stretched to 10.4167 s, and a resume at 89.458 s cuts irregular ones first: the ABR
    /// is given those cuts, not `index × SEGMENT_SECONDS` (which put segment 49's end at 150 s, behind a position of 382 s,
    /// and held the reserve at 0).
    #[test]
    fn a_resumed_stream_of_ten_second_segments_is_measured_on_its_own_cuts() {
        let links = Links::default();
        let device = "test-device-cuts-resume";
        let irregular = [89.79, 95.706, 101.79, 103.081, 104.165, 113.873, 122.29];
        let end_of = |n: i64| if n < 19 { irregular[(n - 12) as usize] } else { 132.706 + 10.4167 * (n - 19) as f64 };
        let mut start = 89.458;
        for n in 12..=49 {
            links.requested(device, n, start, end_of(n));
            start = end_of(n);
        }
        assert_eq!(links.cut_of(device, 49).map(|(_, end)| end), Some(end_of(49)), "segment 49 ends where it was cut");
        assert!((end_of(49) - 382.0) > 60.0, "a position of 382 s leaves about a minute served ahead");
        let length = links.segment_length(device, 50);
        assert!((length - 10.4167).abs() < 1e-6, "the next request's segment is the last cut's length, got {length}");
        assert!((links.segment_length(device, 16) - (103.081 - 101.79)).abs() < 1e-6, "an earlier index takes the cut before it");
        assert_eq!(links.segment_length("test-device-no-cuts", 3), larafin_abr::SEGMENT_SECONDS as f64, "without a cut, the default");
    }

    #[test]
    fn only_the_last_cuts_are_kept() {
        let links = Links::default();
        let device = "test-device-cuts-kept";
        for n in 0..=CUTS_KEPT as i64 {
            links.requested(device, n, n as f64, n as f64 + 1.0);
        }
        assert_eq!(links.cut_of(device, 0), None, "the oldest cut is dropped");
        assert_eq!(links.cut_of(device, CUTS_KEPT as i64).map(|(_, end)| end), Some(CUTS_KEPT as f64 + 1.0));
    }
}
