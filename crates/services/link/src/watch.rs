//! The playback each device is watched through: its reports, the stream it is served and the rung asked of each segment.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use larafin_settings::Transcoding;

use crate::abr;
use crate::direct::check_direct;
use crate::links::Links;

/// The first seconds load the player's buffer: no verdict before.
pub(crate) const STARTUP: Duration = Duration::from_secs(15);

/// After a cap, the segments the player holds still come at the old rate: the next verdict waits for the new ones.
pub(crate) const SETTLE: Duration = Duration::from_secs(60);

/// The reserve, seconds, over which a decision waits for the last one to be served.
const SETTLING_RESERVE: f64 = 20.0;

pub(crate) struct Watch {
    /// The bitrate the device's stream runs at, as last decided for it.
    pub(crate) rate: Option<i64>,
    /// The bitrate of the source as a whole (total, bits per second), when PlaybackInfo knew it.
    pub(crate) source: Option<i64>,
    /// The stream plays the source as stored (no transcode): a stall restarts it, and `back_direct` can bring it back.
    pub(crate) direct: bool,
    /// Since when the link has carried the source's rate, for a transcoded stream (`check_direct`).
    pub(crate) above_since: Option<Instant>,
    /// The link has carried the source's rate long enough: the device's stream is to start again as stored
    /// (`back_to_direct`).
    pub(crate) back_direct: bool,
    pub(crate) started: Instant,
    /// How long after `started` the reports say nothing: the player's buffer loading, or a cap settling.
    pub(crate) quiet: Duration,
    /// Whether the stream can take a cap on its next segment; else the player must start it again (`Verdict::restart`).
    pub(crate) in_place: bool,
    /// The seconds of its segments.
    pub(crate) segment: f64,
    /// The rate of the last segment sent, bits per second: a film's scenes weigh several times its average.
    pub(crate) weight: Option<i64>,
    /// The last verdict made the player start the stream again: the playback that follows settles like a cap does, from
    /// its first report or segment (`awaiting`), not from the cap, whatever the device's history.
    pub(crate) restart: bool,
    /// `started` is yet to be set by the first report or segment of a restarted stream.
    pub(crate) awaiting: bool,
    /// The position has moved since the reports started: the start-up is over. Until then, no verdict within `START_MAX`.
    pub(crate) moved: bool,
    /// (wall time, media seconds, paused) of its last reports.
    pub(crate) reports: VecDeque<(Instant, f64, bool)>,
}

impl Watch {
    pub(crate) fn new(rate: Option<i64>, started: Instant, quiet: Duration) -> Self {
        Self {
            rate,
            source: None,
            direct: false,
            above_since: None,
            back_direct: false,
            started,
            quiet,
            in_place: true,
            segment: larafin_abr::SEGMENT_SECONDS as f64,
            weight: None,
            restart: false,
            awaiting: false,
            moved: false,
            reports: VecDeque::new(),
        }
    }

    /// The first report or segment of a restarted stream: its quiet time counts from now.
    pub(crate) fn heard(&mut self, now: Instant) {
        if self.awaiting {
            self.started = now;
            self.awaiting = false;
        }
    }
}

impl Links {
    /// A playback starts on the device at `rate` bits per second: its reports are measured from now. `source`: the file's rate
    /// to go back to direct play at, bits per second: its peak over 30 s when known, else its average (the playback info
    /// passes the peak, so the link must carry the peak, not only the average, before the stream plays as stored again). `direct`: the file plays as stored (no transcoding URL), so a stall of it starts
    /// it again (`Verdict::restart`) rather than taking a cap in place.
    pub fn started(&self, device: &str, rate: Option<i64>, source: Option<i64>, direct: bool) {
        let device = &self.key(device);
        let mut watches = self.watches.lock().unwrap();
        // A stream a cap restarted settles from its first report or segment, as a cap does: its start-up is that settle.
        let restarted = watches.get(device).is_some_and(|watch| watch.restart);
        let mut watch = Watch::new(rate, Instant::now(), if restarted { SETTLE } else { STARTUP });
        watch.awaiting = restarted;
        watch.source = source;
        watch.direct = direct;
        if direct {
            watch.in_place = false;
        }
        watches.insert(device.to_owned(), watch);
        self.cuts.lock().unwrap().remove(device);
        // The picture size and the held rate belong to the previous stream: a new one takes its own from its first segment.
        self.sizes.lock().unwrap().remove(device);
        self.held.lock().unwrap().remove(device);
        self.devices.start(device);
    }

    /// Segment `n` is asked from the device: its throughput is sampled and its rung decided under `ceiling` bits per second
    /// (`Devices::decide`), starting from the stall cap when none is held; the stream's measured rate follows the rung.
    /// `settling`: the rate decided last is not served yet, so nothing is decided while the player's
    /// reserve is safe and its segments come through.
    pub fn asked(&self, device: &str, n: i64, ceiling: i64, restart: bool, settling: bool, width: &dyn Fn(i64) -> Option<i64>) {
        let sample = self.measure(device, n);
        let device = &self.key(device);
        let now = Instant::now();
        // A segment that came slower than the rate held is news of the link: decided on at once.
        let slow = sample.zip(self.devices.limit(device)).is_some_and(|(bps, rate)| (bps as i64) < rate);
        if settling && !slow && self.devices.held(device).is_some_and(|reserve| reserve >= SETTLING_RESERVE) {
            return;
        }
        let switch = if restart { abr::COPY_RESTART_S } else { abr::RESTART_S };
        let before = self.devices.limit(device);
        self.devices.decide(device, now, ceiling, self.cap(device), switch);
        let after = self.devices.limit(device);
        if after != before && let Some(to) = after {
            tracing::info!(device, from = ?before, to, width = ?width(to), "adaptive bitrate: rung changed");
        }
        if let Some(rate) = after {
            self.rate_changed(device, rate);
        }
        let estimate = self.devices.link_carries(device);
        if let Some(watch) = self.watches.lock().unwrap().get_mut(device)
            && !watch.back_direct
            && check_direct(watch, estimate, now, *laravel::config().section::<Transcoding>().direct_again)
        {
            watch.back_direct = true;
            tracing::info!(device, "link holds the source rate: back to direct play");
        }
    }

    /// The device's stream changed rate in place (a transcode taking its cap): the reports before measured the old one.
    pub fn rate_changed(&self, device: &str, rate: i64) {
        let device = &self.key(device);
        if let Some(watch) = self.watches.lock().unwrap().get_mut(device)
            && watch.rate != Some(rate)
        {
            watch.rate = Some(rate);
            watch.reports.clear();
        }
    }

    /// The device is served a stream at `rate` bits per second, as its segments say: a playback whose PlaybackInfo came
    /// before a restart, or from a client that skips it, is measured too. A rate off by more than a tenth is a new stream.
    /// `in_place`: the stream can take a cap on its next segment (`hls::plan`).
    pub fn serving(&self, device: &str, rate: i64, in_place: bool) {
        let device = &self.key(device);
        let segment = self.segment_length(device, i64::MAX);
        let mut watches = self.watches.lock().unwrap();
        let watch = watches.entry(device.to_owned()).or_insert_with(|| Watch::new(None, Instant::now(), STARTUP));
        watch.heard(Instant::now());
        (watch.in_place, watch.segment) = (in_place, segment);
        match watch.rate {
            None => watch.rate = Some(rate),
            Some(known) if (known - rate).abs() * 10 > known => {
                watch.rate = Some(rate);
                watch.reports.clear();
            }
            Some(_) => {}
        }
    }

    /// The device stopped playing.
    pub fn stopped(&self, device: &str) {
        let device = &self.key(device);
        self.held.lock().unwrap().remove(device);
        self.sizes.lock().unwrap().remove(device);
        self.cuts.lock().unwrap().remove(device);
        self.sending.lock().unwrap().remove(device);
        let mut watches = self.watches.lock().unwrap();
        // A player restarting a stream a cap ended may stop the old one before it asks PlaybackInfo again: the restart is
        // kept for the playback that follows.
        match watches.get(device) {
            Some(watch) if watch.restart => {
                let mut carry = Watch::new(None, Instant::now(), SETTLE);
                carry.restart = true;
                carry.awaiting = true;
                watches.insert(device.to_owned(), carry);
            }
            _ => {
                watches.remove(device);
            }
        }
        self.stop(device);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serving_keeps_the_reports_of_the_same_stream() {
        let links = Links::default();
        let device = "test-device-serving";
        links.started(device, Some(16_000_000), None, false);
        links.report(device, Some(0), false, false);
        links.serving(device, 15_500_000, true);
        assert_eq!(links.watches.lock().unwrap()[device].reports.len(), 1);
        links.serving(device, 8_000_000, true);
        let watches = links.watches.lock().unwrap();
        assert_eq!((watches[device].rate, watches[device].reports.len()), (Some(8_000_000), 0));
    }

    #[test]
    fn a_direct_playback_is_never_capped_in_place() {
        let links = Links::default();
        links.started("test-watch-direct", Some(16_000_000), None, true);
        assert!(!links.watches.lock().unwrap()["test-watch-direct"].in_place);
    }

    #[test]
    fn a_stopped_playback_is_forgotten() {
        let links = Links::default();
        links.started("test-watch-stopped", Some(16_000_000), None, false);
        links.stopped("test-watch-stopped");
        assert!(links.watches.lock().unwrap().is_empty());
    }
}
