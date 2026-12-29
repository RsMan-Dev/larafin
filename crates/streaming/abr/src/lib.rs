//! Server-side adaptive bitrate. The server measures the link from the timing of the player's requests (`link`), and decides
//! each stream's rate from that measurement and the buffer (`decide`). The rate is a rung of the ladder (`ladder`), and it caps
//! the stream's encoder: below the client's max and the source's.
//!
//! The requests of a player that does not pace them arrive as each segment is received, so the interval from a segment's
//! first body byte to the next request is its real receive time, whatever a proxy or the socket buffers absorb. A paced
//! request gives only a lower bound, which never lowers the estimate.

mod decide;
mod ladder;
mod link;

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub use ladder::{index_under, rate};

use decide::{HYBRID_SWITCH_ON, Inputs, REAL_BLIND_S, State, decide_bps};
use link::Link;

/// The persisted average is read with this margin over the rate it measures (a throughput carries a rung with 30 %).
pub(crate) const MARGIN: f64 = 1.3;
pub const KEPT: u64 = 90;
/// The segment duration the server cuts its streams at, seconds.
pub const SEGMENT_SECONDS: u32 = 3;
/// The encoder's restart after a rung change, seconds: no segment is delivered meanwhile, so an up-switch waits until the
/// reserve covers it and a segment.
pub const RESTART_S: f64 = 2.4;
/// A restart of the stream (an fMP4 or HEVC copy, or a copy taking its first cap): the player starts it again, seconds.
pub const COPY_RESTART_S: f64 = 6.0;

/// One device's state: its measurement, and the rules' state of its stream.
struct Device {
    link: Link,
    rules: State,
    /// When the rate was last decided.
    decided: Option<Instant>,
}

impl Device {
    fn new() -> Self {
        Device { link: Link::new(), rules: State::new(), decided: None }
    }
}

/// The longest silence taken for playing while the player's buffer is not known yet. Known, it is that buffer: a player that
/// asks for nothing longer than it holds was paused.
const PAUSED: Duration = Duration::from_secs(120);

/// Every device's state in this process, behind one lock that only these methods take: none of them calls out, so the lock is
/// a leaf, and whoever owns a `Devices` may hold its own locks around a call to it.
#[derive(Default)]
pub struct Devices {
    map: Mutex<HashMap<String, Device>>,
}

impl Devices {
    /// Runs `f` on `device`'s state, created when it has none.
    fn with<T>(&self, device: &str, f: impl FnOnce(&mut Device) -> T) -> T {
        let mut devices = self.map.lock().unwrap();
        f(devices.entry(device.to_owned()).or_insert_with(Device::new))
    }

    /// Whether `device`'s persisted window is still to be read: once per stream.
    pub fn needs_window(&self, device: &str) -> bool {
        !self.map.lock().unwrap().get(device).is_some_and(|d| d.link.loaded)
    }

    /// Seeds `device`'s stream from its persisted window's mean (None when there is none), once per stream.
    pub fn seed(&self, device: &str, mean: Option<f64>) {
        self.with(device, |d| {
            if !d.link.loaded {
                d.link.seed = mean;
                d.link.loaded = true;
            }
        })
    }

    /// The device starts a playback: its reserve, rules and measurement are its own from now.
    pub fn start(&self, device: &str) {
        self.map.lock().unwrap().insert(device.to_owned(), Device::new());
    }

    /// Ends `device`'s stream and drops its state. Returns whether a real sample was measured, so its live window is to be stored.
    pub fn end(&self, device: &str) -> bool {
        self.map.lock().unwrap().remove(device).is_some_and(|d| d.link.delivered)
    }

    /// The rate the device's rung runs at, bit/s; None before its first decision. At the client's max too: the max is a rate the
    /// stream is held to, not "no cap".
    pub fn limit(&self, device: &str) -> Option<i64> {
        self.map.lock().unwrap().get(device)?.rules.rate.map(|bps| rate(index_under(bps as i64)))
    }

    /// The throughput of `device` for the logs, bit/s: its last sample's, else the persisted average's; None before either.
    pub fn estimate(&self, device: &str) -> Option<f64> {
        self.map.lock().unwrap().get(device).and_then(|d| d.link.estimate())
    }

    /// The seconds `device`'s player fills to, learnt in this stream; None until it was seen full.
    pub fn fills_to(&self, device: &str) -> Option<f64> {
        self.map.lock().unwrap().get(device)?.link.player.fills_to()
    }

    /// The seconds `device` holds past its position now; None before its first report.
    pub fn held(&self, device: &str) -> Option<f64> {
        self.map.lock().unwrap().get(device)?.link.reserve(Instant::now())
    }

    /// What the device's link is known to carry now, bit/s (`Link::carries`); None when nothing fresh is known.
    pub fn link_carries(&self, device: &str) -> Option<f64> {
        self.map.lock().unwrap().get(device)?.link.carries(Instant::now())
    }

    /// A progress report of the device: its position, in seconds.
    pub fn report(&self, device: &str, now: Instant, position: f64, paused: bool) {
        self.with(device, |d| d.link.report(now, position, paused))
    }

    /// The request for segment `start..end` of the device: a seek restarts its rules.
    pub fn requested(&self, device: &str, start: f64, end: f64) {
        self.with(device, |d| {
            if d.link.requested(start, end) {
                d.rules.restart();
            }
        })
    }

    /// Segment `index` of `bytes` was delivered to the device, its end `end` on the file's timeline and its first body byte polled
    /// at `body_at`. It is measured by the next request, if that asks for `index + 1` (`asked`).
    pub fn delivered_to(&self, device: &str, index: i64, end: f64, body_at: Instant, bytes: usize) {
        self.with(device, |d| {
            d.rules.ignore = d.rules.ignore.saturating_sub(1);
            d.link.delivered_to(index, end, body_at, bytes)
        })
    }

    /// `delivered_to` for a segment of the stream's own length (the segments the device was given at its start).
    pub fn delivered(&self, device: &str, index: i64, body_at: Instant, bytes: usize) {
        self.with(device, |d| {
            let end = (index + 1) as f64 * d.link.segment;
            d.link.delivered_to(index, end, body_at, bytes)
        })
    }

    /// Segment `index` of `seg` seconds is asked from the device at `now`. Returns the throughput of the real sample it measures
    /// (the delivery of the segment before, when that one was paced by nothing), bit/s; see `Link::asked`.
    pub fn asked(&self, device: &str, now: Instant, index: i64, seg: f64) -> Option<f64> {
        self.with(device, |d| d.link.asked(device, now, index, seg))
    }

    /// Decides the device's rate for the segment asked, under the client's max `ceiling_bps` (total rate, audio included), and the
    /// stall cap `cap` the rate starts from when none is held. `switch_s` is the delivery cost of a switch (`RESTART_S` in place,
    /// `COPY_RESTART_S` for a restart). Logs each decision.
    pub fn decide(&self, device: &str, now: Instant, ceiling_bps: i64, cap: Option<i64>, switch_s: f64) {
        let floor = rate(0) as f64;
        // The player's max: the fine rung at or under the ceiling, so the rate decided never passes the ceiling.
        let client = rate(index_under(ceiling_bps.max(0))) as f64;
        self.with(device, |d| {
            let Device { link, rules, decided } = d;
            let reserve = link.reserve(now);
            // Each real sample counts by its own age. With the buffer full the player is paced: a real sample older than
            // `REAL_BLIND_S` no longer reads the link, and the blind search takes over (it is kept under a low buffer, where the
            // throughput rule needs it).
            let fresh = link.last_real.is_some_and(|at| now.duration_since(at).as_secs_f64() <= REAL_BLIND_S);
            let real = link.measured_recent(now).filter(|_| fresh || reserve.is_some_and(|r| r < HYBRID_SWITCH_ON));
            let retried = std::mem::take(&mut link.retries) > 0;
            // The start: the persisted average over the margin, else the stall cap, else the client's own ask, as Jellyfin starts
            // it: the segments that follow measure the link.
            let start = link.seed.map(|bps| bps / MARGIN).or(cap.map(|c| c as f64)).unwrap_or(client).clamp(floor, client);
            // After a pause the rate held tells of the link before it: a fall just before would last for minutes, climbed out of step
            // by step. The stream starts as a new one would, unless it held more.
            let holds = link.player.fills_to().map_or(PAUSED, Duration::from_secs_f64);
            let paused = decided.replace(now).is_some_and(|at| now.duration_since(at) > holds);
            if paused && rules.rate.is_some_and(|rate| rate < start) {
                rules.restart();
                rules.rate = Some(start);
            }
            // Past the reserve the player asks again at, what it holds says nothing of the link: a full player lets it run down to there.
            let enough = link.player.again;
            if let Some(enough) = enough {
                rules.level(enough);
            }
            let reserve = reserve.map(|r| enough.map_or(r, |enough| r.min(enough)));
            let inputs = Inputs {
                reserve,
                real,
                goodput: link.goodput(now),
                segment: link.segment,
                switch_s,
                retried,
                client,
                start,
                samples: link.real_samples,
            };
            let to = decide_bps(rules, &inputs);
            tracing::info!(
                device,
                reserve = ?inputs.reserve.map(|r| (r * 10.0).round() / 10.0),
                real = ?inputs.real.map(|e| e as i64),
                lower = ?link.lower.map(|(bps, _)| bps as i64),
                bola = rules.bola,
                blind_top = ?rules.blind_top.map(|b| b as i64),
                to = to as i64,
                "adaptive bitrate: decision"
            );
        })
    }

    /// The end on the file's timeline of segment `index` of the device's stream, at its segment length.
    pub fn segment_end(&self, device: &str, index: i64) -> f64 {
        let segment = self.with(device, |d| d.link.segment);
        (index + 1) as f64 * segment
    }

    /// The device stalled under `cap` bits/s: the link samples of the stall are dropped, and the log says where it restarts.
    pub fn stalled(&self, device: &str, cap: i64) {
        self.with(device, |d| d.link.stalled());
        tracing::info!(device, to = rate(index_under(cap)), "adaptive bitrate: stalled, reset to the stall cap");
    }

    /// The state the test made for `device`, which the methods keep: a test reads or sets it directly.
    #[cfg(test)]
    fn of<T>(&self, device: &str, f: impl FnOnce(&mut Device) -> T) -> T {
        f(self.map.lock().unwrap().get_mut(device).unwrap())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MBIT: i64 = 1_000_000;

    #[test]
    fn at_the_max_the_limit_is_the_clients_top_rung() {
        // Nothing measured and no start: the stream starts at the client's max, which is its own top rung. The limit is that
        // rung, not None: None would hand the stream back to the URL's rate.
        let devices = Devices::default();
        let device = "test-device-limit-at-max";
        devices.start(device);
        devices.decide(device, Instant::now(), 3 * MBIT, None, 0.0);
        assert_eq!(devices.limit(device), Some(rate(index_under(3 * MBIT))), "the limit at the max is the client's top rung");
        devices.end(device);
    }

    #[test]
    fn after_a_pause_a_rate_that_had_fallen_starts_again_from_the_links_average() {
        let devices = Devices::default();
        let device = "test-device-paused";
        let after = |held: f64, gap: u64| {
            devices.start(device);
            devices.seed(device, Some(3e6));
            let t0 = Instant::now();
            devices.decide(device, t0, 20 * MBIT, None, 0.0);
            devices.of(device, |d| d.rules.rate = Some(held));
            devices.decide(device, t0 + Duration::from_secs(gap), 20 * MBIT, None, 0.0);
            let rate = devices.of(device, |d| d.rules.rate.unwrap());
            devices.end(device);
            rate
        };
        assert!(after(0.4e6, 1800) >= 3e6 / MARGIN * 0.99, "the average, not the fall before the pause");
        assert!(after(0.4e6, 3) < 1e6, "no pause: the rate climbs as before");
        assert_eq!(after(6e6, 1800), after(6e6, 3), "a rate above the average is decided as without a pause");
    }

    /// The buffer of `d` is served up to `end` seconds (what the reserve counts after a delivery).
    fn served_to(devices: &Devices, d: &str, end: f64) {
        devices.of(d, |d| d.link.served = Some(end));
    }

    #[test]
    fn the_estimate_weights_each_delivery_by_its_bytes() {
        // A 0.6 MB burst at 31 Mbit/s, then a 7 MB segment at 9 Mbit/s, both measured through `asked`: the estimate is the
        // bytes over the receive time (about 9.5 Mbit/s), not the mean of the two rates (20 Mbit/s).
        let devices = Devices::default();
        let device = "weighted-estimate-test";
        let t0 = Instant::now();
        let small = 600_000usize;
        let large = 7_000_000usize;
        let small_receive = small as f64 * 8.0 / 31e6;
        let large_receive = large as f64 * 8.0 / 9e6;
        let wait = Duration::from_millis(100);
        // Segment 0: asked, then delivered; the request for segment 1 arrives when its body has been received.
        devices.asked(device, t0, 0, 3.0);
        let body0 = t0 + wait;
        devices.delivered_to(device, 0, 3.0, body0, small);
        let asked1 = body0 + Duration::from_secs_f64(small_receive);
        devices.asked(device, asked1, 1, 3.0);
        let body1 = asked1 + wait;
        devices.delivered_to(device, 1, 6.0, body1, large);
        let asked2 = body1 + Duration::from_secs_f64(large_receive);
        devices.asked(device, asked2, 2, 3.0);
        let estimate = devices.of(device, |d| d.link.measured_recent(asked2)).unwrap();
        let weighted = (small + large) as f64 * 8.0 / (small_receive + large_receive);
        assert!((estimate - weighted).abs() < 0.05e6, "bytes-weighted {estimate} bit/s, expected {weighted}");
        assert!(estimate < 12e6, "not the mean of the rates: {estimate} bit/s");
    }

    #[test]
    fn a_paused_players_late_request_is_no_sample_a_playing_ones_is() {
        // Segments of 10.4 s: the request for segment 1 comes 15 s after segment 0's, more than a segment later. Paused,
        // the wait is the pause; playing, from a player that never reported (filling its buffer), it is the link's.
        let seg = 10.4167;
        let bytes = 1_300_000usize;
        let run = |device: &str, paused: Option<bool>| {
            let devices = Devices::default();
            let t0 = Instant::now();
            devices.asked(device, t0, 0, seg);
            devices.requested(device, 0.0, seg);
            devices.delivered_to(device, 0, seg, t0 + Duration::from_millis(100), bytes);
            if let Some(paused) = paused {
                devices.report(device, t0 + Duration::from_secs(1), 1.0, paused);
            }
            devices.asked(device, t0 + Duration::from_secs(15), 1, seg)
        };
        assert!(run("late-paused-test", Some(true)).is_none(), "a paused player's wait is not measured");
        assert!(run("late-filling-test", None).is_some(), "a filling player's late request is the link's");
    }

    #[test]
    fn the_sample_is_the_bytes_over_the_receive_time_less_the_server_wait() {
        let devices = Devices::default();
        let d = "abr-unit-server-wait";
        let t0 = Instant::now();
        devices.start(d);
        devices.asked(d, t0, 0, 3.0);
        // The first body byte comes 1 s after the request arrived: the server waited, the player did not receive.
        devices.delivered(d, 0, t0 + Duration::from_secs(1), 1_000_000);
        // Arrival of segment 1 at t0 + 3 s: receive time 3 - 1 = 2 s, 8 Mbit in 2 s = 4 Mbit/s (not 8 / 3 = 2.7).
        let kept = devices.asked(d, t0 + Duration::from_secs(3), 1, 3.0).expect("a real sample");
        assert_eq!(kept, 4e6);
        assert_eq!(devices.estimate(d), Some(4e6));
    }

    #[test]
    fn a_sample_needs_the_next_segment_in_sequence() {
        let devices = Devices::default();
        let d = "abr-unit-sequence";
        let t0 = Instant::now();
        devices.start(d);
        devices.asked(d, t0, 0, 3.0);
        devices.delivered(d, 0, t0, 1_000_000);
        // A seek: the request is for segment 5, not 1: nothing is measured from segment 0.
        assert!(devices.asked(d, t0 + Duration::from_secs(1), 5, 3.0).is_none());
        // A delivery of an index that was not the last request is not kept either.
        devices.asked(d, t0 + Duration::from_secs(2), 6, 3.0);
        devices.delivered(d, 5, t0 + Duration::from_secs(2), 1_000_000);
        assert!(devices.asked(d, t0 + Duration::from_secs(3), 7, 3.0).is_none());
    }

    #[test]
    fn an_aborted_segment_is_no_sample_and_the_next_request_measures_nothing_from_it() {
        let devices = Devices::default();
        let d = "abr-unit-aborted";
        let t0 = Instant::now();
        devices.start(d);
        devices.asked(d, t0, 0, 3.0);
        devices.delivered(d, 0, t0, 1_000_000);
        // Segment 1 is asked, its body is dropped: no delivery is recorded for it.
        devices.asked(d, t0 + Duration::from_secs(1), 1, 3.0);
        // Segment 2 comes after the abort: its predecessor (1) was not delivered, so there is no sample.
        assert!(devices.asked(d, t0 + Duration::from_secs(2), 2, 3.0).is_none());
    }

    #[test]
    fn a_retry_is_no_sample_but_a_stall_signal() {
        let devices = Devices::default();
        let d = "abr-unit-retry";
        let t0 = Instant::now();
        devices.start(d);
        devices.asked(d, t0, 0, 3.0);
        devices.delivered(d, 0, t0, 1_000_000);
        assert!(devices.asked(d, t0 + Duration::from_secs(1), 1, 3.0).is_some());
        // Segment 1's body reached the device, then the same index is asked again: no sample, and it is counted as a stall signal.
        devices.delivered(d, 1, t0 + Duration::from_millis(1500), 1_000_000);
        assert!(devices.asked(d, t0 + Duration::from_secs(2), 1, 3.0).is_none());
        assert_eq!(devices.map.lock().unwrap().get(d).map(|x| x.link.retries), Some(1));
    }

    #[test]
    fn a_segment_asked_again_before_its_body_is_no_stall_signal() {
        let devices = Devices::default();
        let d = "abr-unit-late-server";
        let t0 = Instant::now();
        devices.start(d);
        devices.asked(d, t0, 0, 3.0);
        devices.delivered(d, 0, t0, 1_000_000);
        devices.asked(d, t0 + Duration::from_secs(1), 1, 3.0);
        // Segment 1's body never started (the server was late producing it): asking it again is no stall signal, no sample.
        assert!(devices.asked(d, t0 + Duration::from_secs(9), 1, 3.0).is_none());
        let map = devices.map.lock().unwrap();
        let dev = &map.get(d).unwrap().link;
        assert_eq!(dev.retries, 0, "a repeat before the body began is not a retry");
        assert_eq!(dev.pending, Some((1, t0 + Duration::from_secs(9))), "the repeat is the pending request");
    }

    #[test]
    fn an_interval_under_fifty_milliseconds_is_no_sample() {
        let devices = Devices::default();
        let d = "abr-unit-tiny";
        let t0 = Instant::now();
        devices.start(d);
        devices.asked(d, t0, 0, 3.0);
        devices.delivered(d, 0, t0 + Duration::from_millis(990), 1_000_000);
        assert!(devices.asked(d, t0 + Duration::from_secs(1), 1, 3.0).is_none());
    }

    #[test]
    fn a_paced_lower_bound_never_lowers_the_estimate() {
        let devices = Devices::default();
        let d = "abr-unit-paced";
        let t0 = Instant::now();
        devices.start(d);
        devices.report(d, t0, 0.0, false);
        devices.asked(d, t0, 0, 3.0);
        devices.delivered(d, 0, t0, 1_000_000);
        // A real 8 Mbit/s sample first, while the reserve is not yet known.
        assert!(devices.asked(d, t0 + Duration::from_secs(1), 1, 3.0).is_some());
        // The player then asks a segment each 3 s and holds the same 60 s: it is full, and waits before each request.
        let ask = |k: i64, held: f64| {
            let now = t0 + Duration::from_secs(1 + 3 * k as u64);
            devices.report(d, now, 3.0 * k as f64, false);
            served_to(&devices, d, 3.0 * k as f64 + held);
            devices.delivered(d, k, now - Duration::from_secs(3), 250_000);
            devices.asked(d, now, k + 1, 3.0)
        };
        ask(1, 60.0);
        for k in 2..=5 {
            assert!(ask(k, 60.0).is_none(), "paced: not kept");
        }
        assert_eq!(devices.fills_to(d), Some(60.0), "its own full reserve is learnt");
        // The link falls: the reserve does, and the late request measures it.
        assert!(ask(6, 40.0).is_some(), "a fall is no pacing");
    }

    #[test]
    fn a_player_that_lets_its_reserve_run_down_is_not_a_falling_link() {
        let mut player = link::Player::default();
        for held in [50.0, 53.0, 80.0, 110.0, 119.0] {
            assert!(!player.asked(held, 3.0), "filling at {held}");
        }
        assert!(player.asked(50.0, 3.0), "full at 119, it asks again at 50");
        assert_eq!(player.again, Some(50.0));
        for held in [60.0, 90.0, 118.0] {
            player.asked(held, 3.0);
        }
        assert!(player.asked(50.5, 3.0), "the same again");
        for held in [80.0, 118.0] {
            player.asked(held, 3.0);
        }
        assert!(!player.asked(70.0, 3.0), "elsewhere than where it asks again: the link fell");
    }
}
