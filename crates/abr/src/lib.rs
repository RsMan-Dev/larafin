//! Server-side adaptive bitrate, after BBA (Huang et al., "A Buffer-Based Approach to Rate Adaptation", SIGCOMM 2014). The
//! rung follows the buffer: the reserve is the seconds the player holds past its position. Below the reservoir the stream
//! runs at the floor, past the reservoir plus the cushion at the ceiling, and between the rate map is linear in rate. A rung
//! is climbed to only when the map exceeds the next rung up, and left downward only when the map falls below the next rung
//! down (BBA-1's hysteresis; no timer). Throughput is measured from the spacing of the requests: a player that does not
//! pace requests the next segment as the last one is received, so the interval from the last segment's first body byte to
//! the next request is its real receive time, whatever a proxy or the socket buffers absorb. It caps the rung (a safety
//! cap, and the startup's step up, BBA-2), and seeds a new stream from the device's persisted average. A paced request
//! gives only a lower bound, which never lowers anything.
//! The rung caps the stream's rate (`network::limit`), below the client's max and the source's.

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

mod dynamic;
mod hybrid;
// The comfort resolution for a bitrate (design 11.5). Pure; not consumed by this crate's controllers yet.
#[allow(dead_code)]
mod resolution;
#[cfg(test)] mod traces;


/// The first rung, and the ladder's step: rung `k` is `BASE * STEP^k` bit/s, so that caches of a rung are reused.
const BASE: f64 = 300_000.0;
const STEP: f64 = 1.1;
/// The margin a throughput carries a rung with (the startup step, the safety cap, the persisted start).
const MARGIN: f64 = 1.3;
/// BBA's reservoir, seconds: below it the stream runs at the floor.
const RESERVOIR: f64 = 12.0;
/// BBA's cushion, as a share of the player's target: the rate map reaches the ceiling at the reservoir plus the cushion.
const CUSHION: f64 = 0.8;
/// The player's target is the largest reserve seen over `TARGET_WINDOW` seconds, `TARGET` seconds until one is seen.
const TARGET_WINDOW: f64 = 120.0;
const TARGET: f64 = 50.0;
/// The media seconds of real (non-paced) samples the safety cap is taken over.
const REAL_SECONDS: f64 = 30.0;
/// The fast estimate's window, seconds of media (`Device::measured_recent`): about three segments.
const FAST_SECONDS: f64 = 9.0;
/// The throughputs of a device's last deliveries, kept for its persisted average.
const WINDOW: usize = 100;
/// The window is written to the database store every this many deliveries, and at the stream's end.
const SAVE_EVERY: u32 = 10;
pub const KEY: &str = "hls.throughput.";
/// The persisted window's lifetime, days.
pub const KEPT: u64 = 90;
/// A delivery under this many bytes is too small to measure a link.
const SAMPLE_MIN: usize = 32_000;
/// The segment duration the server cuts its streams at, seconds (`larafin`'s `hls::SEGMENT_SECONDS`).
pub const SEGMENT_SECONDS: u32 = 3;
const SEGMENT: f64 = SEGMENT_SECONDS as f64;
/// The encoder's restart after a rung change, seconds: no segment is delivered meanwhile, so an up-switch waits until the
/// reserve covers it and a segment.
pub const RESTART_S: f64 = 2.4;
/// A restart of the stream (an fMP4 or HEVC copy, or a copy taking its first cap): the player starts it again, seconds.
pub const COPY_RESTART_S: f64 = 6.0;
/// A bitrate change in place (same codec, same size, the encoder's `set_video_bitrate` on the running encode): no segment is
/// lost, so its cost is no delivery gap. What it costs instead is the convergence lag (`CONVERGE`).
pub const IN_PLACE_S: f64 = 0.0;
/// The share of the way from the rate held to the new one that each of the segments after an in-place change reaches,
/// measured on the running encode (scratchpad `runs/verify-ip-find0-1.txt`): 8 to 2 Mbit/s gives 4.1 then 1.8-2.0; 2 to 6
/// gives 3.8, 5.3 then 5.6-6.4. The VBV (2 s) and the rate control's memory are why the first segment is not the target.
pub const CONVERGE: [f64; 2] = [0.55, 0.9];
/// The hysteresis of an up-switch: at least this many rungs (about a third more rate), so that its restart pays for itself.
/// A down-switch is never held: the buffer decides it, and it is made before the buffer runs out.
const HOLD_UP: i64 = 3;
/// A switch whose restart and segment take less than this share of the reserve is absorbed by the buffer: it is made at
/// any size (the hold is sized to the switch's cost against the buffer).
const ABSORBED: f64 = 4.0;
/// An interval under this many seconds is no measurement.
const MIN_INTERVAL: f64 = 0.05;
/// A probe to a rung is held off this long after its first failure (DESIGN R4: 20 segments of 3 s); each further failure doubles
/// the hold, up to `BACKOFF_MAX`, so that a link which keeps failing a rung is not probed into it every minute.
const PROBE_HOLD: f64 = 60.0;
/// The most a rung's hold grows to after repeated failures, seconds.
const BACKOFF_MAX: f64 = 960.0;
/// A drop within this many seconds of a probe to the rung is that probe's failure.
const PROBE_FAIL_WINDOW: f64 = 120.0;
/// A rung held this long without a drop forgives its failures, seconds.
const BACKOFF_RESET: f64 = 600.0;
/// Real samples older than this are expired: an old capacity cap cannot block probing forever (DESIGN R6). Two minutes is the
/// player's target window (`TARGET_WINDOW`): the reserve and the link are judged over the same span.
const REAL_MAX_AGE: f64 = 120.0;
/// The latency fit's deliveries: at least `FIT_MIN`, the last `FIT_KEPT`; its link is never past `FIT_MAX_GAIN` times
/// the samples' mean (a fit on noisy points is bounded).
const FIT_MIN: usize = 4;
const FIT_KEPT: usize = 20;
const FIT_MAX_GAIN: f64 = 8.0;
/// The goodput's deliveries: the last `GOODPUT_S` of media, at least `GOODPUT_MIN` of them.
const GOODPUT_S: f64 = 15.0;
const GOODPUT_MIN: usize = 3;
/// A request this far from the furthest one asked is a seek: the reserve starts again from it.
const SEEK: f64 = 6.0;
/// The top rung `index_under` searches: 5.7e13 bit/s, past any link. It bounds a non-finite estimate: `rate` saturates there,
/// and an unbounded search would never end.
const TOP_RUNG: i64 = 200;

/// Fine rungs per decision rung. The fine ladder (`STEP`) is the set of caps; the decision picks only from every
/// `DECISION_STRIDE`-th rung, so adjacent decision rungs are at least 1.5x apart (1.1^5 = 1.61). Apple's HLS Authoring
/// Specification advises adjacent variants 1.5-2x apart, and sparse ladders are what keep BBA's rung changes rare: each
/// change costs a restart (`RESTART_S`), so a 10 % step would pay it on every small buffer move.
const DECISION_STRIDE: i64 = 5;

/// The decision rung at or below `k`: the stride's multiple, or `client` (the client's max, the top of the ladder) when `k`
/// reaches it, since the client's own rung is always allowed as the top.
pub fn decision_floor(k: i64, client: i64, stride: i64) -> i64 {
    if k >= client { client } else { k - k.rem_euclid(stride) }
}

/// The bitrate of rung `k`, in bit/s.
pub fn rate(k: i64) -> i64 {
    (BASE * STEP.powi(k as i32)).round() as i64
}

/// The highest rung whose rate is at most `bps`, up to `TOP_RUNG`; the first one when none is.
pub fn index_under(bps: i64) -> i64 {
    if bps < rate(0) {
        return 0;
    }
    let mut k = ((bps as f64 / BASE).ln() / STEP.ln()).floor().clamp(0.0, TOP_RUNG as f64) as i64;
    while k > 0 && rate(k) > bps {
        k -= 1;
    }
    while k < TOP_RUNG && rate(k + 1) <= bps {
        k += 1;
    }
    k
}

/// The seconds the player holds past `position`: the furthest segment asked, less the position now, which moved on since
/// the report unless paused.
pub fn reserve(requested: f64, position: f64, since_report: f64, paused: bool) -> f64 {
    // The position moves on while playing since the last report, but never past what was served: a stalled or paused
    // player holds the reserve it had, and the reserve is never negative.
    let now = if paused { position } else { (position + since_report).min(requested) };
    (requested - now).max(0.0)
}

/// BBA's rate map, bit/s: the floor's rate while the reserve is under the reservoir, the ceiling's past the reservoir plus
/// the cushion (`CUSHION` of the player's `target`), linear in rate between.
pub fn rate_map(reserve: f64, target: f64, floor: i64, ceiling: i64) -> f64 {
    let (low, high) = (rate(floor) as f64, rate(ceiling) as f64);
    let cushion = (CUSHION * target).max(1.0);
    if reserve <= RESERVOIR {
        low
    } else if reserve >= RESERVOIR + cushion {
        high
    } else {
        low + (high - low) * (reserve - RESERVOIR) / cushion
    }
}

/// BBA-1's choice on rung `current` from the rate map `map`: up to the rung the map supports only when the map exceeds the
/// next rung up; down to the rung the map supports only when the map falls below the next rung down; else the rung holds.
/// Clamped to `ceiling`.
pub fn bba(current: i64, map: f64, ceiling: i64) -> i64 {
    bba_on(current, map, ceiling, 1, ceiling)
}

/// `bba` on the decision rungs: every `stride`-th fine rung, the client's max `client` always allowed. The neighbours are
/// the adjacent decision rungs; a map reading is taken down to the decision rung it reaches.
pub fn bba_on(current: i64, map: f64, ceiling: i64, stride: i64, client: i64) -> i64 {
    let base = decision_floor(current, client, stride);
    let up = if current >= client { i64::MAX } else { base + stride };
    let down = if current % stride == 0 { current - stride } else { base };
    let to = if up <= ceiling && map >= rate(up) as f64 {
        decision_floor(index_under(map as i64), client, stride)
    } else if down >= 0 && map < rate(down) as f64 {
        decision_floor(index_under(map as i64), client, stride)
    } else {
        current
    };
    to.clamp(0, ceiling)
}

/// The throughputs of a device's last `WINDOW` deliveries, bit/s, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Window(VecDeque<f64>);

impl Window {
    pub fn push(&mut self, bps: f64) {
        self.0.push_back(bps);
        while self.0.len() > WINDOW {
            self.0.pop_front();
        }
    }

    /// The mean over the window; None while it is empty.
    pub fn mean(&self) -> Option<f64> {
        (!self.0.is_empty()).then(|| self.0.iter().sum::<f64>() / self.0.len() as f64)
    }

    pub fn count(&self) -> usize {
        self.0.len()
    }
}

/// The last delivered segment, for the request that follows it: its index, its size, the instant its request arrived, and
/// the instant its first body byte was polled (the server's wait for it is between the two).
#[derive(Debug, Clone, Copy)]
struct Prev {
    index: i64,
    bytes: usize,
    arrived: Instant,
    body_at: Instant,
}

/// Pushes a sample of `seconds` media into `window`, dropping the oldest until `REAL_SECONDS` of media are kept.
fn push_window(window: &mut VecDeque<(f64, f64)>, bps: f64, seconds: f64) {
    window.push_back((bps, seconds));
    let mut media: f64 = window.iter().map(|(_, s)| s).sum();
    while media - window.front().map_or(0.0, |(_, s)| *s) >= REAL_SECONDS {
        let (_, s) = window.pop_front().unwrap_or_default();
        media -= s;
    }
}

/// Per device state.
struct Device {
    /// The rung the stream runs at, from its last decision; None before it (the start rung is then used).
    rung: Option<i64>,
    /// Whether the window was read from the cache, once per stream.
    loaded: bool,
    /// The persisted window's mean at the stream's start.
    seed: Option<f64>,
    /// Deliveries since the window was last written to the database store.
    since_save: u32,
    /// The end of the furthest segment asked, seconds on the file's timeline.
    requested: Option<f64>,
    /// The end of the furthest segment delivered: the buffer counts only what was served (a request in flight is no buffer).
    served: Option<f64>,
    /// The last progress report: (wall time, position seconds, paused).
    position: Option<(Instant, f64, bool)>,
    /// The reserves seen at the decisions, for the player's target.
    reserves: VecDeque<(Instant, f64)>,
    /// BBA-2's startup: until the reserve reaches the reservoir, the rung climbs only when the measured throughput carries it.
    startup: bool,
    /// The duration of the segment asked last, seconds.
    segment: f64,
    /// The last delivery, awaiting the request that measures it.
    prev: Option<Prev>,
    /// The real (non-paced) samples over the last `REAL_SECONDS` of media: (bit/s, seconds).
    real: VecDeque<(f64, f64)>,
    /// The last sample taken, real or a lower bound: for the logs.
    last_bps: Option<f64>,
    /// Whether a delivery was measured.
    delivered: bool,
    /// The last request's index and arrival, awaiting its delivery.
    pending: Option<(i64, Instant)>,
    /// The index of the last request, to recognize a retry of it.
    last_index: Option<i64>,
    /// Retries since the last decision: each is a stall signal.
    retries: u32,
    /// The index whose body began to be delivered to the device, if any. A repeated request for it means the link failed to
    /// carry it (a stall); a repeat for an index whose body never started means the server was late (no stall signal).
    body_started: Option<i64>,
    /// The instant of the last real (unpaced) sample: older than `REAL_MAX_AGE`, the samples are expired.
    last_real: Option<Instant>,
    /// The number of real (unpaced) samples kept so far, never reset: `Hybrid` counts the segments measured since its last
    /// up-move by it, so an up-move waits for the segment encoded at the new rate.
    real_samples: u64,
    /// The last probe up: the rung it went to, and when.
    probed: Option<(i64, Instant)>,
    /// Per rung, the failed probes to it and the instant it may be probed again.
    backoff: HashMap<i64, (u32, Instant)>,
    /// The instant the rung held was last changed.
    held_since: Option<Instant>,
    /// The most recent paced sample, a lower bound on the link, bit/s, and when it was taken (`Hybrid` reads it; `Larafin` does not).
    lower: Option<(f64, Instant)>,
    /// The real samples over the last `REAL_SECONDS` of media, each with its instant: `Hybrid` reads only those still fresh
    /// (`measured_recent`), so a sample minutes old never counts with a new one. The bytes and receive seconds are kept too,
    /// so the estimate can weight each sample by its bytes. (bit/s, media seconds, instant, bytes, receive seconds.)
    recent: VecDeque<(f64, f64, Instant, f64, f64)>,
    /// The last real deliveries as (bytes, receive seconds, instant), for the latency fit (`link_fit`).
    timed: VecDeque<(f64, f64, Instant)>,
}

impl Device {
    fn new() -> Self {
        Device {
            rung: None,
            loaded: false,
            seed: None,
            since_save: 0,
            requested: None,
            served: None,
            position: None,
            reserves: VecDeque::new(),
            startup: true,
            segment: SEGMENT,
            prev: None,
            real: VecDeque::new(),
            last_bps: None,
            delivered: false,
            pending: None,
            last_index: None,
            retries: 0,
            body_started: None,
            last_real: None,
            real_samples: 0,
            probed: None,
            backoff: HashMap::new(),
            held_since: None,
            lower: None,
            recent: VecDeque::new(),
            timed: VecDeque::new(),
        }
    }

    /// The seconds the player holds past its position now.
    fn reserve(&self, now: Instant) -> Option<f64> {
        let (at, position, paused) = self.position?;
        let since = now.duration_since(at).as_secs_f64();
        // Before the first delivery the furthest request stands in for it.
        Some(reserve(self.served.or(self.requested)?, position, since, paused))
    }

    /// The player's target, seconds: the largest reserve over the last `TARGET_WINDOW`; `TARGET` until one is seen.
    fn target(&mut self, now: Instant) -> f64 {
        while self.reserves.front().is_some_and(|(at, _)| now.duration_since(*at).as_secs_f64() > TARGET_WINDOW) {
            self.reserves.pop_front();
        }
        self.reserves.iter().map(|(_, r)| *r).reduce(f64::max).unwrap_or(TARGET)
    }

    /// The mean of the real samples over the last `REAL_SECONDS` of media, bit/s; None without one.
    fn measured(&self) -> Option<f64> {
        (!self.real.is_empty()).then(|| self.real.iter().map(|(bps, _)| bps).sum::<f64>() / self.real.len() as f64)
    }

    /// The bytes-weighted throughput of the real samples of age at most `REAL_MAX_AGE` (among the last `REAL_SECONDS` of
    /// media), bit/s: Σ bytes · 8 / Σ receive seconds. A small segment's burst then counts for its bytes, not as one sample of
    /// many. None when none is that fresh. Each sample's own age counts, unlike `measured`, which averages every sample in the
    /// window.
    fn measured_recent(&self, now: Instant) -> Option<f64> {
        let (bytes, receive) = self
            .recent
            .iter()
            .filter(|(_, _, at, _, _)| now.duration_since(*at).as_secs_f64() <= REAL_MAX_AGE)
            .fold((0.0, 0.0), |(b, t), &(_, _, _, bytes, receive)| (b + bytes, t + receive));
        if receive <= 0.0 {
            return None;
        }
        let weighted = bytes * 8.0 / receive;
        // A small segment's receive time is mostly the request's round trip: the fit takes the latency off.
        let fit = self.link_fit(now);
        let slow = fit.map_or(weighted, |(link, _)| link.clamp(weighted, FIT_MAX_GAIN * weighted));
        // dash.js's fast and slow estimates, the lower one kept: the last `FAST_SECONDS` of media, weighted the same way,
        // see a link that fell long before the whole window does. It only lowers the estimate.
        // Each delivery's round trip, when the fit found one, is taken off as it is for the slow estimate.
        let latency = fit.map_or(0.0, |(_, l)| l);
        let (mut media, mut fb, mut ft) = (0.0, 0.0, 0.0);
        for &(_, seconds, at, bytes, receive) in self.recent.iter().rev() {
            if media >= FAST_SECONDS || now.duration_since(at).as_secs_f64() > REAL_MAX_AGE {
                break;
            }
            media += seconds;
            fb += bytes;
            ft += (receive - latency).max(receive * 0.1);
        }
        let fast = (ft > 0.0).then(|| fb * 8.0 / ft);
        Some(fast.map_or(slow, |f| slow.min(f)))
    }

    /// The link from the fresh real deliveries, bit/s, and the round trip, seconds: receive = latency + bytes / link, fitted by least squares over
    /// segments of different sizes. None with fewer than `FIT_MIN` of them, sizes too alike (max under twice the min), or a
    /// fit that is no latency model (a slope or latency below zero).
    fn link_fit(&self, now: Instant) -> Option<(f64, f64)> {
        let pts: Vec<(f64, f64)> = self
            .timed
            .iter()
            .filter(|(_, _, at)| now.duration_since(*at).as_secs_f64() <= REAL_MAX_AGE)
            .map(|&(b, t, _)| (b, t))
            .collect();
        if pts.len() < FIT_MIN {
            return None;
        }
        let (lo, hi) = pts.iter().fold((f64::MAX, 0.0f64), |(lo, hi), &(b, _)| (lo.min(b), hi.max(b)));
        if hi < 2.0 * lo {
            return None;
        }
        let n = pts.len() as f64;
        let mb = pts.iter().map(|p| p.0).sum::<f64>() / n;
        let mt = pts.iter().map(|p| p.1).sum::<f64>() / n;
        let sbb: f64 = pts.iter().map(|p| (p.0 - mb).powi(2)).sum();
        let sbt: f64 = pts.iter().map(|p| (p.0 - mb) * (p.1 - mt)).sum();
        let slope = sbt / sbb;
        let latency = mt - slope * mb;
        (slope > 0.0 && latency >= 0.0).then(|| (8.0 / slope, latency))
    }

    /// The goodput of the last fresh real deliveries, bit/s: their bytes over their receive time, the round trip included, so a
    /// small segment reads low. None with fewer than `GOODPUT_MIN` of them over `GOODPUT_S` of media.
    fn goodput(&self, now: Instant) -> Option<f64> {
        let (mut media, mut bytes, mut receive, mut count) = (0.0, 0.0, 0.0, 0);
        for &(_, seconds, at, b, t) in self.recent.iter().rev() {
            if media >= GOODPUT_S || now.duration_since(at).as_secs_f64() > REAL_MAX_AGE {
                break;
            }
            media += seconds;
            bytes += b;
            receive += t;
            count += 1;
        }
        (count >= GOODPUT_MIN && receive > 0.0).then(|| bytes * 8.0 / receive)
    }

    /// The median of the last `n` real samples, bit/s; None with fewer than three. One low sample among them never sets it.
    fn recent_median(&self, n: usize) -> Option<f64> {
        if self.real.len() < 3 {
            return None;
        }
        let mut last: Vec<f64> = self.real.iter().rev().take(n).map(|(bps, _)| *bps).collect();
        last.sort_by(f64::total_cmp);
        let mid = last.len() / 2;
        Some(if last.len() % 2 == 1 { last[mid] } else { (last[mid - 1] + last[mid]) / 2.0 })
    }

    /// The throughput, bit/s, for the logs: the last sample's, else the persisted average's.
    fn estimate(&self) -> Option<f64> {
        self.last_bps.or(self.seed)
    }
}

static DEVICES: LazyLock<Mutex<HashMap<String, Device>>> = LazyLock::new(Default::default);

/// A real sample, to be kept in `device`'s live window, persisted when `persist` says so.
pub struct Delivered {
    /// The throughput of the sample, bit/s.
    pub bps: f64,
    /// Whether the window is due for the database store.
    pub persist: bool,
}

/// Whether `device`'s persisted window is still to be read: once per stream.
pub fn needs_window(device: &str) -> bool {
    !DEVICES.lock().unwrap().get(device).is_some_and(|d| d.loaded)
}

/// Seeds `device`'s stream from its persisted window's mean (None when there is none), once per stream.
pub fn seed(device: &str, mean: Option<f64>) {
    let mut devices = DEVICES.lock().unwrap();
    let d = devices.entry(device.to_owned()).or_insert_with(Device::new);
    if !d.loaded {
        d.seed = mean;
        d.loaded = true;
    }
}

/// Ends `device`'s stream and drops its state. Returns whether a sample was measured, so its live window is to be persisted.
pub fn end(device: &str) -> bool {
    DEVICES.lock().unwrap().remove(device).is_some_and(|d| d.delivered)
}

/// The rate the device's rung runs at, bit/s; None before its first decision.
pub fn limit(device: &str) -> Option<i64> {
    DEVICES.lock().unwrap().get(device)?.rung.map(rate)
}

/// The throughput of `device` for the logs, bit/s: its last sample's, else the persisted average's; None before either.
pub fn estimate(device: &str) -> Option<f64> {
    DEVICES.lock().unwrap().get(device).and_then(Device::estimate)
}

/// The seconds `device` holds past its position now; None before its first report.
pub fn held(device: &str) -> Option<f64> {
    DEVICES.lock().unwrap().get(device)?.reserve(Instant::now())
}

/// How long a paced sample stands as evidence of the link (`link_carries`), seconds.
const LOWER_MAX_AGE: f64 = 30.0;

/// What the device's link is known to carry now, bit/s: the larger of the fresh real estimate (`measured_recent`) and the
/// last paced sample, a lower bound, while it is recent. None when neither is fresh: unknown, which is no evidence either way.
pub fn link_carries(device: &str) -> Option<f64> {
    let now = Instant::now();
    let devices = DEVICES.lock().unwrap();
    let d = devices.get(device)?;
    let real = d.measured_recent(now);
    let lower = d.lower.filter(|(_, at)| now.duration_since(*at).as_secs_f64() <= LOWER_MAX_AGE).map(|(bps, _)| bps);
    match (real, lower) {
        (Some(r), Some(l)) => Some(r.max(l)),
        (r, l) => r.or(l),
    }
}

/// The device starts a playback: its reserve, target and startup are its own from now.
pub fn start(device: &str) {
    DEVICES.lock().unwrap().insert(device.to_owned(), Device::new());
}

/// A progress report of the device: its position, in seconds.
pub fn report(device: &str, now: Instant, position: f64, paused: bool) {
    let mut devices = DEVICES.lock().unwrap();
    devices.entry(device.to_owned()).or_insert_with(Device::new).position = Some((now, position, paused));
}

/// Segment `index` of `bytes` was delivered to the device, its first body byte polled at `body_at`. It is measured by the next
/// request, if that asks for `index + 1` (`asked`). Only the request made for `index` itself is its pair: a segment not asked
/// (a retry of an older one, a seek) is not delivered as a sample. A segment under `SAMPLE_MIN` is not measured.
pub fn delivered(device: &str, index: i64, body_at: Instant, bytes: usize) {
    let segment = DEVICES.lock().unwrap().entry(device.to_owned()).or_insert_with(Device::new).segment;
    delivered_to(device, index, (index + 1) as f64 * segment, body_at, bytes);
}

/// `delivered` for a segment that ends at `end` seconds on the file's timeline (a segment of any length: the buffer counts it).
pub fn delivered_to(device: &str, index: i64, end: f64, body_at: Instant, bytes: usize) {
    let mut devices = DEVICES.lock().unwrap();
    let d = devices.entry(device.to_owned()).or_insert_with(Device::new);
    // The body of this segment began to reach the device: any size counts.
    d.body_started = Some(index);
    // The buffer counts what was served: this segment's end, whatever its size.
    d.served = Some(d.served.map_or(end, |s| s.max(end)));
    if bytes < SAMPLE_MIN {
        return;
    }
    if let Some((asked, arrived)) = d.pending
        && asked == index
    {
        d.delivered = true;
        d.prev = Some(Prev { index, bytes, arrived, body_at });
    }
}

/// Segment `index` of `seg` seconds is asked from the device at `now`, the request's arrival. Its sample is that of the
/// segment asked before, delivered, when this is the next one in sequence:
///
/// * throughput = bytes / (arrival(n+1) - arrival(n) - server_wait(n)), the receive time of n, which is what the request
///   for n+1 waits for; a denominator under `MIN_INTERVAL` is no sample;
/// * a request made while paced (the reserve at the target, or the interval over the segment's media with the reserve not
///   falling) gives a lower bound: it may raise the estimate, it is never kept as a real sample;
/// * a repeated request for `index` is no sample, and no change to the pending delivery's sample; it is a retry (a stall
///   signal) only when the body of `index` had begun to be delivered and the reserve is short (unknown, or under
///   `RESERVOIR`): a repeat for a body that never started means the server was late, not the link, and a repeat with a
///   healthy reserve is a variant change of the player.
///
/// Returns the real sample to keep, when there is one.
pub fn asked(device: &str, now: Instant, index: i64, seg: f64) -> Option<Delivered> {
    let mut devices = DEVICES.lock().unwrap();
    let d = devices.entry(device.to_owned()).or_insert_with(Device::new);
    if d.last_index == Some(index) {
        // The player does not hold the segment it asks again: its length comes off what was served, but no further back
        // than the segment's own start. The delivery that follows sets it again.
        let start = index as f64 * seg;
        if let Some(served) = d.served.filter(|&s| s > start) {
            d.served = Some((served - seg).max(start));
        }
        // A repeat is a stall signal only when the link failed to carry the segment's body, and the player was short of
        // buffer: the body had begun, and the reserve is unknown or under two segments. When the body never started, the server
        // was late producing it (a restart after a rung change). A player that switches variant asks the last segment again
        // with a healthy reserve: no stall either. In all these cases no sample.
        let reserve = d.reserve(now);
        let link = d.body_started == Some(index) && reserve.is_none_or(|r| r < 2.0 * d.segment);
        if link {
            d.retries += 1;
        }
        tracing::info!(device, index, link, reserve = ?reserve, "adaptive bitrate: segment asked again");
        d.pending = Some((index, now));
        return None;
    }
    d.last_index = Some(index);
    let target = d.target(now);
    let reserve = d.reserve(now);
    let previous_reserve = d.reserves.back().map(|(_, r)| *r);
    let prev_seg = d.segment;
    d.segment = seg;
    let prev = d.prev.take();
    d.pending = Some((index, now));
    let p = prev.filter(|p| p.index == index - 1)?;
    let server_wait = p.body_at.saturating_duration_since(p.arrived).as_secs_f64();
    let interval = now.saturating_duration_since(p.arrived).as_secs_f64();
    let receive = now.saturating_duration_since(p.body_at).as_secs_f64();
    if receive < MIN_INTERVAL {
        return None;
    }
    let bps = p.bytes as f64 * 8.0 / receive;
    d.last_bps = Some(bps);
    tracing::trace!(device, bps, interval, server_wait, "adaptive bitrate: a delivery measured");
    // Paced: the player waits for its buffer to drain, so its requests come once per segment of media, and its reserve holds
    // (a link-limited player's reserve falls while it waits). The target is no test here: it is the largest reserve seen,
    // which is the reserve itself while the buffer fills.
    // Two signals, either one: the buffer is near the player's target (the target is the largest reserve seen, which
    // overshoots by a segment, so two segments below it; and never under two reservoirs, so the fill is not paced at once),
    // or the requests come a segment apart while the reserve holds (a paced player waits for playback, a link-limited one
    // waits for the download, and its reserve falls).
    let near_target = reserve.is_some_and(|r| r >= (target - 2.0 * prev_seg).max(2.0 * RESERVOIR));
    let steady = interval >= 0.95 * prev_seg && reserve.is_some_and(|r| previous_reserve.is_some_and(|q| r >= q - 0.5));
    // A request later than a segment of media from a paused player measures the pause, not the link. A playing one's late
    // request is the player's wait when its reserve held (`steady`), the link's when it fell; before its first report the
    // player fills its buffer, so a late request there is the link's.
    let paused = d.position.is_some_and(|(_, _, paused)| paused);
    let late = interval > prev_seg && paused;
    let paced = near_target || steady || late;
    if paced {
        // A paced request's sample is a lower bound only (its receive time is overstated by the wait): it is no capacity.
        d.lower = Some((bps, now));
        return None;
    }
    push_window(&mut d.real, bps, prev_seg);
    d.recent.push_back((bps, prev_seg, now, p.bytes as f64, receive));
    d.timed.push_back((p.bytes as f64, receive, now));
    while d.timed.len() > FIT_KEPT {
        d.timed.pop_front();
    }
    let mut media: f64 = d.recent.iter().map(|(_, s, ..)| s).sum();
    while media - d.recent.front().map_or(0.0, |(_, s, ..)| *s) >= REAL_SECONDS {
        let (_, s, ..) = d.recent.pop_front().unwrap_or((0.0, 0.0, now, 0.0, 0.0));
        media -= s;
    }
    d.last_real = Some(now);
    d.real_samples += 1;
    d.since_save += 1;
    let persist = d.since_save >= SAVE_EVERY;
    if persist {
        d.since_save = 0;
    }
    Some(Delivered { bps, persist })
}

/// The end of segment `start..end` asked from the device: the furthest one the player holds.
pub fn requested(device: &str, start: f64, end: f64) {
    let mut devices = DEVICES.lock().unwrap();
    let d = devices.entry(device.to_owned()).or_insert_with(Device::new);
    d.requested = Some(match d.requested {
        Some(r) if (start - r).abs() <= SEEK => r.max(end),
        _ => {
            // A seek: what was served is before it, and nothing after it is served yet.
            d.served = None;
            end
        }
    });
}

/// The rung a stream starts from: the one held; else the persisted average over `MARGIN`; else the stall cap's (the link
/// carried it); else the floor's two rungs up. Never above the ceiling.
pub fn start_rung(cap: Option<i64>, held: Option<i64>, seed: Option<f64>, ceiling: i64) -> i64 {
    held.or(seed.map(|s| index_under((s / MARGIN) as i64)))
        .or(cap.map(index_under))
        .unwrap_or(2)
        .min(ceiling)
}

/// The device stalled under `cap` bits/s: its rung drops to the cap's, and it starts again in BBA-2's startup.
pub fn stalled(device: &str, cap: i64) {
    let mut devices = DEVICES.lock().unwrap();
    let d = devices.entry(device.to_owned()).or_insert_with(Device::new);
    d.rung = Some(index_under(cap));
    d.startup = true;
    d.reserves.clear();
    d.real.clear();
    d.recent.clear();
    d.timed.clear();
    tracing::info!(device, to = rate(index_under(cap)), "adaptive bitrate: stalled, reset to the stall cap");
}

/// Decides the device's rung for a segment asked, under the client's max `ceiling_bps` (total rate, audio included), and
/// the stall cap `cap` the rung starts from when none is held. The safety cap: with a real sample over the last
/// `REAL_SECONDS`, no rung above its throughput over `MARGIN`. `width_of` gives the width a rate normalizes to (logged).
/// Logs each change.
pub fn decide(device: &str, now: Instant, ceiling_bps: i64, cap: Option<i64>, width_of: &dyn Fn(i64) -> Option<i64>) {
    decide_at_cost(device, now, ceiling_bps, cap, width_of, RESTART_S);
}

/// `decide`, for a switch costing `switch_s` seconds of delivery (`RESTART_S` in place, `COPY_RESTART_S` a restart).
pub fn decide_at_cost(device: &str, now: Instant, ceiling_bps: i64, cap: Option<i64>, width_of: &dyn Fn(i64) -> Option<i64>, switch_s: f64) {
    let mut devices = DEVICES.lock().unwrap();
    let d = devices.entry(device.to_owned()).or_insert_with(Device::new);
    let reserve = d.reserve(now);
    if let Some(r) = reserve {
        d.reserves.push_back((now, r));
    }
    let target = d.target(now);
    // Real samples expire (DESIGN R6): an old cap is unknown, which permits a probe.
    let fresh = d.last_real.is_some_and(|at| now.duration_since(at).as_secs_f64() <= REAL_MAX_AGE);
    let measured = if fresh { d.measured() } else { None };
    // The estimate: the real samples' mean. Paced samples are lower bounds of the rung's own rate, so they never set it.
    let estimate = measured;
    let client = index_under(ceiling_bps);
    // The decision picks from the decision rungs only (`DECISION_STRIDE`); the client's max is always allowed as the top.
    let stride = DECISION_STRIDE;
    let grid = |k: i64| decision_floor(k, client, stride);
    // Up-moves are bounded by the estimate over the margin.
    let ceiling = match estimate {
        Some(bps) => grid(client.min(index_under((bps / MARGIN) as i64))),
        None => client,
    };
    let current = grid(start_rung(cap, d.rung, d.seed, client));
    // A single sample is no reason to go down (a player's hiccup, a delayed request): a capacity drop needs the median of the
    // last five real samples to say so too. The buffer needs no such corroboration: under the reservoir it is the hard safety.
    // (MPC and FESTIVE act on the median or harmonic mean of recent throughputs; BBA takes the buffer as the primary signal.)
    let median_cap = if fresh { d.recent_median(5).map(|m| grid(client.min(index_under((m / MARGIN) as i64)))) } else { None };
    let corroborated = reserve.is_some_and(|r| r < RESERVOIR) || median_cap.is_some_and(|m| m < current);
    // The map's top: the estimate's rung when it is corroborated, else the rung held (never a single sample's capacity).
    // Uncorroborated, the map's top is one stride above the rung held (DESIGN R3): a top at the client max would make the map
    // huge at any reserve above the reservoir, and the rung would jump to it.
    let top = if corroborated { ceiling.min(median_cap.unwrap_or(ceiling)) } else { ceiling.min(grid(current + stride)).max(current) };
    let top = grid(top);
    let retried = std::mem::take(&mut d.retries) > 0;
    let mut to = if d.startup {
        match reserve {
            // The reservoir is reached: the map decides from the next request, not this one (the map reads the floor below it).
            Some(r) if r >= RESERVOIR => {
                d.startup = false;
                current
            }
            // BBA-2: up while the estimate carries the next rungs; a step is at least `HOLD_UP`, as the switches are.
            _ if estimate.is_some_and(|bps| bps / MARGIN >= rate(grid(current + stride)) as f64) => grid(current + stride).min(ceiling),
            _ => current,
        }
    } else {
        bba_on(current, rate_map(reserve.unwrap_or(0.0), target, 0, top), top, stride, client)
    }
    .clamp(0, top);
    // Under the reservoir the buffer runs out before a switch is paid: the stream drops to the rung the measured link sustains
    // (`top`, the corroborated estimate), not to the floor, which the map gives below the reservoir. Unmeasured, the map's floor.
    if reserve.is_some_and(|r| r < RESERVOIR) && estimate.is_some() && to < current {
        to = top.min(current);
    }
    // A down-move above the reservoir needs the measured link to corroborate it (the median of the last five real samples
    // no longer sustains the rung held). Without that, the map alone would drop a rung the link carries: the cushion is
    // long, so a reserve just over the reservoir maps near the floor, and the drop costs a restart and a climb back.
    if to < current && !corroborated {
        to = current;
    }
    // The probe (DESIGN R4): with the reserve at the paced threshold, one stride up is tried regardless of the samples, which
    // cannot show a link above the rung held. It is held off for `PROBE_HOLD` after a drop, and it is not made while a real
    // sample corroborates the rung held. A failed probe drains the reserve and is reverted by the corroborated drop (R5).
    let probe_threshold = (target - 2.0 * d.segment).max(2.0 * RESERVOIR);
    // A rung that failed is held off for its backoff (DESIGN R3): no probe to it before the hold ends.
    let up = grid(current + stride);
    let blocked = d.backoff.get(&up).is_some_and(|(_, until)| now < *until);
    let probing = !d.startup && !corroborated && !blocked && reserve.is_some_and(|r| r >= probe_threshold);
    if probing && up > current && up <= ceiling {
        to = up;
    }
    // A retry is a stall signal: one rung down from the one held, once per retry.
    if retried && current > 0 {
        to = to.min(current - 1);
    }
    // Hysteresis, sized to the switch's cost: an up-switch pays the restart's delivery gap, so it moves at least `HOLD_UP`
    // rungs, unless the buffer absorbs the gap many times over (`ABSORBED`); the reserve must cover the gap and one segment. A down-switch is never held: it is forced
    // under the reservoir and otherwise decided by the buffer, before the buffer runs out (a stall signal is forced too).
    let forced = retried || (to < current && reserve.is_some_and(|r| r < RESERVOIR));
    if to > current && !forced {
        let far = to - current >= HOLD_UP;
        let cost = switch_s + d.segment;
        let held = reserve.unwrap_or(0.0);
        let covered = held >= cost;
        let absorbed = held >= ABSORBED * cost;
        if !(covered && (far || absorbed)) {
            to = current;
        }
    }
    // A drop within `PROBE_FAIL_WINDOW` of a probe to this rung fails it: the hold doubles per failure.
    if to < current
        && let Some((rung, at)) = d.probed
        && rung == current
        && now.duration_since(at).as_secs_f64() <= PROBE_FAIL_WINDOW
    {
        let entry = d.backoff.entry(current).or_insert((0, now));
        entry.0 += 1;
        let hold = (PROBE_HOLD * 2f64.powi(entry.0 as i32 - 1)).min(BACKOFF_MAX);
        entry.1 = now + Duration::from_secs_f64(hold);
        d.probed = None;
    }
    // A rung held for `BACKOFF_RESET` without a drop forgives its failures.
    if d.held_since.is_some_and(|since| now.duration_since(since).as_secs_f64() >= BACKOFF_RESET) {
        d.backoff.remove(&current);
    }
    if to > current {
        d.probed = Some((to, now));
    }
    d.rung = Some(to);
    if to != current {
        d.held_since = Some(now);
        tracing::info!(
            device,
            from = rate(current),
            to = rate(to),
            reserve = ?reserve,
            target,
            measured = ?measured,
            width = ?width_of(rate(to)),
            "adaptive bitrate: rung changed"
        );
    }
}

/// The decision interface the simulator drives: the measurement inputs (`start`, `report`, `requested`, `delivered_to`,
/// `asked`) and the rate decision (`decide`, `limit`). Two implementations: larafin's controller (`Larafin`) and dash.js's
/// DYNAMIC strategy (`dynamic::Dynamic`). Selected by `controller()` from `ABR_CONTROLLER`.
pub trait Decider: Sync {
    fn start(&self, device: &str);
    fn report(&self, device: &str, now: Instant, position: f64, paused: bool);
    fn requested(&self, device: &str, start: f64, end: f64);
    fn delivered_to(&self, device: &str, index: i64, end: f64, body_at: Instant, bytes: usize);
    fn asked(&self, device: &str, now: Instant, index: i64, seg: f64) -> Option<Delivered>;
    /// Decides the rung for the segment asked; `switch_s` is the switch's delivery cost (larafin charges it; dash.js does not).
    fn decide(&self, device: &str, now: Instant, ceiling_bps: i64, cap: Option<i64>, switch_s: f64);
    fn limit(&self, device: &str) -> Option<i64>;
    fn end(&self, device: &str) -> bool;
}

/// larafin's controller: the free functions above.
pub struct Larafin;

impl Decider for Larafin {
    fn start(&self, device: &str) {
        start(device)
    }
    fn report(&self, device: &str, now: Instant, position: f64, paused: bool) {
        report(device, now, position, paused)
    }
    fn requested(&self, device: &str, start: f64, end: f64) {
        requested(device, start, end)
    }
    fn delivered_to(&self, device: &str, index: i64, end: f64, body_at: Instant, bytes: usize) {
        delivered_to(device, index, end, body_at, bytes)
    }
    fn asked(&self, device: &str, now: Instant, index: i64, seg: f64) -> Option<Delivered> {
        asked(device, now, index, seg)
    }
    fn decide(&self, device: &str, now: Instant, ceiling_bps: i64, cap: Option<i64>, switch_s: f64) {
        decide_at_cost(device, now, ceiling_bps, cap, &|_| None, switch_s)
    }
    fn limit(&self, device: &str) -> Option<i64> {
        limit(device)
    }
    fn end(&self, device: &str) -> bool {
        end(device)
    }
}

/// dash.js's DYNAMIC strategy, ported (`dynamic.rs`).
pub struct Dynamic;

impl Decider for Dynamic {
    fn start(&self, device: &str) {
        dynamic::start(device)
    }
    fn report(&self, device: &str, now: Instant, position: f64, paused: bool) {
        dynamic::report(device, now, position, paused)
    }
    fn requested(&self, device: &str, start: f64, end: f64) {
        dynamic::requested(device, start, end)
    }
    fn delivered_to(&self, device: &str, index: i64, end: f64, body_at: Instant, bytes: usize) {
        dynamic::delivered_to(device, index, end, body_at, bytes)
    }
    fn asked(&self, device: &str, now: Instant, index: i64, seg: f64) -> Option<Delivered> {
        dynamic::asked(device, now, index, seg)
    }
    fn decide(&self, device: &str, now: Instant, ceiling_bps: i64, cap: Option<i64>, _switch_s: f64) {
        dynamic::decide(device, now, ceiling_bps, cap)
    }
    fn limit(&self, device: &str) -> Option<i64> {
        dynamic::limit(device)
    }
    fn end(&self, device: &str) -> bool {
        dynamic::end(device)
    }
}

/// The controller the simulator runs: larafin's unless `ABR_CONTROLLER` is `dynamic` or `hybrid`.
pub fn controller() -> &'static dyn Decider {
    static LARAFIN: Larafin = Larafin;
    static DYNAMIC: Dynamic = Dynamic;
    static HYBRID: hybrid::Hybrid = hybrid::Hybrid;
    match std::env::var("ABR_CONTROLLER").as_deref() {
        Ok("dynamic") => &DYNAMIC,
        Ok("hybrid") => &HYBRID,
        _ => &LARAFIN,
    }
}

/// The controller the server runs: the hybrid (`hybrid::Hybrid`) unless `ABR_CONTROLLER` is `larafin` or `dynamic`.
pub fn serving() -> &'static dyn Decider {
    static LARAFIN: Larafin = Larafin;
    static DYNAMIC: Dynamic = Dynamic;
    static HYBRID: hybrid::Hybrid = hybrid::Hybrid;
    match std::env::var("ABR_CONTROLLER").as_deref() {
        Ok("larafin") => &LARAFIN,
        Ok("dynamic") => &DYNAMIC,
        _ => &HYBRID,
    }
}

/// The end on the file's timeline of segment `index` of the device's stream, at its segment length (`delivered`).
pub fn segment_end(device: &str, index: i64) -> f64 {
    let segment = DEVICES.lock().unwrap().entry(device.to_owned()).or_insert_with(Device::new).segment;
    (index + 1) as f64 * segment
}

/// The name of the controller `controller()` returns, for the summary lines.
pub fn controller_name() -> &'static str {
    match std::env::var("ABR_CONTROLLER").as_deref() {
        Ok("dynamic") => "dynamic",
        Ok("hybrid") => "hybrid",
        _ => "larafin",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The decision rung the policy holds for `bps`: the fine rung under it, on the decision grid.
    fn grid_index(bps: i64) -> i64 {
        decision_floor(index_under(bps), index_under(100_000_000), DECISION_STRIDE)
    }

    #[test]
    fn the_latency_fit_finds_the_link_under_small_segments() {
        // 15 Mbit/s behind a 0.25 s round trip: the per-segment means read 2 to 7 Mbit/s, the fit the link.
        let now = Instant::now();
        let mut d = Device::new();
        for bytes in [56_000.0, 90_000.0, 130_000.0, 300_000.0, 420_000.0, 736_000.0] {
            let receive = 0.25 + bytes * 8.0 / 15e6;
            d.recent.push_back((bytes * 8.0 / receive, 3.0, now, bytes, receive));
            d.timed.push_back((bytes, receive, now));
        }
        let link = d.measured_recent(now).unwrap();
        assert!((link - 15e6).abs() < 0.2e6, "fit: {link}");
        // Sizes too alike: no fit, the mean.
        let mut e = Device::new();
        for bytes in [400_000.0, 410_000.0, 420_000.0, 430_000.0] {
            let receive = 0.25 + bytes * 8.0 / 15e6;
            e.recent.push_back((bytes * 8.0 / receive, 3.0, now, bytes, receive));
            e.timed.push_back((bytes, receive, now));
        }
        assert!(e.measured_recent(now).unwrap() < 10e6);
    }

    #[test]
    fn the_estimate_weights_each_delivery_by_its_bytes() {
        // A 0.6 MB burst at 31 Mbit/s, then a 7 MB segment at 9 Mbit/s, both measured through `asked`: the estimate is the
        // bytes over the receive time (about 9.5 Mbit/s), not the mean of the two rates (20 Mbit/s).
        let device = "weighted-estimate-test";
        end(device);
        let t0 = Instant::now();
        let small = 600_000usize;
        let large = 7_000_000usize;
        let small_receive = small as f64 * 8.0 / 31e6;
        let large_receive = large as f64 * 8.0 / 9e6;
        let wait = Duration::from_millis(100);
        // Segment 0: asked, then delivered; the request for segment 1 arrives when its body has been received.
        asked(device, t0, 0, SEGMENT);
        let body0 = t0 + wait;
        delivered_to(device, 0, SEGMENT, body0, small);
        let asked1 = body0 + Duration::from_secs_f64(small_receive);
        asked(device, asked1, 1, SEGMENT);
        let body1 = asked1 + wait;
        delivered_to(device, 1, 2.0 * SEGMENT, body1, large);
        let asked2 = body1 + Duration::from_secs_f64(large_receive);
        asked(device, asked2, 2, SEGMENT);
        let estimate = {
            let devices = DEVICES.lock().unwrap();
            devices.get(device).unwrap().measured_recent(asked2).unwrap()
        };
        let weighted = (small + large) as f64 * 8.0 / (small_receive + large_receive);
        assert!((estimate - weighted).abs() < 0.05e6, "bytes-weighted {estimate} bit/s, expected {weighted}");
        assert!(estimate < 12e6, "not the mean of the rates: {estimate} bit/s");
        end(device);
    }

    #[test]
    fn a_paused_players_late_request_is_no_sample_a_playing_ones_is() {
        // Segments of 10.4 s: the request for segment 1 comes 15 s after segment 0's, more than a segment later. Paused,
        // the wait is the pause; playing, from a player that never reported (filling its buffer), it is the link's.
        let seg = 10.4167;
        let bytes = 1_300_000usize;
        let run = |device: &str, paused: Option<bool>| {
            end(device);
            let t0 = Instant::now();
            asked(device, t0, 0, seg);
            requested(device, 0.0, seg);
            delivered_to(device, 0, seg, t0 + Duration::from_millis(100), bytes);
            if let Some(paused) = paused {
                report(device, t0 + Duration::from_secs(1), 1.0, paused);
            }
            let sample = asked(device, t0 + Duration::from_secs(15), 1, seg);
            end(device);
            sample
        };
        assert!(run("late-paused-test", Some(true)).is_none(), "a paused player's wait is not measured");
        assert!(run("late-filling-test", None).is_some(), "a filling player's late request is the link's");
    }

    #[test]
    fn an_absurd_estimate_is_bounded_not_a_hang() {
        // A fit's `8 / slope` can be infinite or past i64: the search still ends, at the top rung.
        assert_eq!(index_under(i64::MAX), TOP_RUNG);
        assert_eq!(index_under(i64::MAX / 2), TOP_RUNG);
        assert!(index_under(9_000_000) < TOP_RUNG);
    }

    #[test]
    fn the_ladder_is_geometric_from_the_floor() {
        assert_eq!(rate(0), 300_000);
        assert_eq!(rate(1), 330_000);
        assert_eq!(index_under(330_000), 1);
        assert_eq!(index_under(329_999), 0);
        assert_eq!(index_under(100), 0);
        for k in 0..40 {
            assert_eq!(index_under(rate(k)), k);
        }
    }

    #[test]
    fn the_reserve_moves_on_while_playing_and_not_while_paused() {
        assert_eq!(reserve(10.0, 4.0, 2.0, false), 4.0);
        assert_eq!(reserve(10.0, 4.0, 2.0, true), 6.0);
    }

    #[test]
    fn the_rate_map_is_the_floor_under_the_reservoir_and_the_ceiling_past_the_cushion() {
        let (floor, top) = (0, 20);
        assert_eq!(rate_map(RESERVOIR, 50.0, floor, top), rate(floor) as f64);
        assert_eq!(rate_map(RESERVOIR + CUSHION * 50.0, 50.0, floor, top), rate(top) as f64);
        assert_eq!(rate_map(1000.0, 50.0, floor, top), rate(top) as f64);
        let mid = rate_map(RESERVOIR + CUSHION * 25.0, 50.0, floor, top);
        let halfway = (rate(floor) as f64 + rate(top) as f64) / 2.0;
        assert!((mid - halfway).abs() < 1.0, "{mid} {halfway}");
    }

    #[test]
    fn a_rung_climbs_only_when_the_map_exceeds_the_next_one_up() {
        assert_eq!(bba(3, rate(4) as f64 - 1.0, 50), 3, "under the next rung up, the rung holds");
        assert_eq!(bba(3, rate(4) as f64, 50), 4, "at the next rung up, it climbs");
        assert_eq!(bba(3, rate(9) as f64, 50), 9, "the map supports the rung it reaches");
    }

    #[test]
    fn a_rung_falls_only_when_the_map_falls_below_the_next_one_down() {
        assert_eq!(bba(5, rate(4) as f64, 50), 5, "at the next rung down, the rung holds");
        assert_eq!(bba(5, rate(4) as f64 - 1.0, 50), 3, "below it, to the rung the map supports");
    }

    #[test]
    fn the_ceiling_bounds_every_pick() {
        assert_eq!(bba(4, f64::MAX / 2.0, 2), 2);
        assert_eq!(bba(9, 1.0, 20), 0);
    }

    #[test]
    fn the_target_is_the_largest_reserve_seen_and_fifty_seconds_until_one_is() {
        let t0 = Instant::now();
        let mut d = Device::new();
        assert_eq!(d.target(t0), TARGET);
        d.reserves.push_back((t0, 20.0));
        d.reserves.push_back((t0 + Duration::from_secs(10), 35.0));
        d.reserves.push_back((t0 + Duration::from_secs(20), 30.0));
        assert_eq!(d.target(t0 + Duration::from_secs(20)), 35.0);
        // Past the window the older reserves are forgotten.
        assert_eq!(d.target(t0 + Duration::from_secs(140)), 30.0);
    }

    #[test]
    fn a_stream_starts_from_the_persisted_average_over_the_margin_then_the_cap_then_two_rungs_up() {
        assert_eq!(start_rung(Some(9_000_000), Some(7), Some(9_000_000.0), 50), 7, "a held rung wins");
        assert_eq!(start_rung(Some(9_000_000), None, Some(13_000_000.0), 50), index_under(10_000_000));
        assert_eq!(start_rung(Some(3_000_000), None, None, 50), index_under(3_000_000), "the stall cap");
        assert_eq!(start_rung(None, None, None, 50), 2, "the floor's two rungs up");
        assert_eq!(start_rung(None, None, None, 1), 1, "never above the ceiling");
    }

    #[test]
    fn the_window_keeps_the_last_100_and_its_mean_is_right() {
        let mut w = Window::default();
        for i in 0..150 {
            w.push(i as f64);
        }
        assert_eq!(w.count(), 100);
        assert_eq!(w.mean(), Some((50..150).map(|i| i as f64).sum::<f64>() / 100.0));
    }

    #[test]
    fn startup_steps_up_one_rung_while_the_measured_throughput_carries_the_next() {
        let d = "abr-unit-startup";
        let t0 = Instant::now();
        start(d);
        report(d, t0, 0.0, false);
        // The reserve is 7 s at the next request: over the switch's restart and a segment (2.4 + 3 s), under the reservoir.
        requested(d, 0.0, 8.0);
        served_to(d, 8.0);
        asked(d, t0, 0, 3.0);
        delivered(d, 0, t0, 1_000_000);
        // 1 MB from its first body byte to the next request: 8 Mbit/s, a real sample (the reserve is under the target).
        asked(d, t0 + Duration::from_secs(1), 1, 3.0);
        decide(d, t0 + Duration::from_secs(1), 100_000_000, Some(3_000_000), &|_| None);
        assert_eq!(limit(d), Some(rate(grid_index(3_000_000) + DECISION_STRIDE)), "one decision rung up (1.5x or more), not the map's");
    }

    #[test]
    fn the_sample_is_the_bytes_over_the_receive_time_less_the_server_wait() {
        let d = "abr-unit-server-wait";
        let t0 = Instant::now();
        start(d);
        asked(d, t0, 0, 3.0);
        // The first body byte comes 1 s after the request arrived: the server waited, the player did not receive.
        delivered(d, 0, t0 + Duration::from_secs(1), 1_000_000);
        // Arrival of segment 1 at t0 + 3 s: receive time 3 - 1 = 2 s, 8 Mbit in 2 s = 4 Mbit/s (not 8 / 3 = 2.7).
        let kept = asked(d, t0 + Duration::from_secs(3), 1, 3.0).expect("a real sample");
        assert_eq!(kept.bps, 4e6);
        assert_eq!(estimate(d), Some(4e6));
    }

    #[test]
    fn a_sample_needs_the_next_segment_in_sequence() {
        let d = "abr-unit-sequence";
        let t0 = Instant::now();
        start(d);
        asked(d, t0, 0, 3.0);
        delivered(d, 0, t0, 1_000_000);
        // A seek: the request is for segment 5, not 1: nothing is measured from segment 0.
        assert!(asked(d, t0 + Duration::from_secs(1), 5, 3.0).is_none());
        // A delivery of an index that was not the last request is not kept either.
        asked(d, t0 + Duration::from_secs(2), 6, 3.0);
        delivered(d, 5, t0 + Duration::from_secs(2), 1_000_000);
        assert!(asked(d, t0 + Duration::from_secs(3), 7, 3.0).is_none());
    }

    #[test]
    fn an_aborted_segment_is_no_sample_and_the_next_request_measures_nothing_from_it() {
        let d = "abr-unit-aborted";
        let t0 = Instant::now();
        start(d);
        asked(d, t0, 0, 3.0);
        delivered(d, 0, t0, 1_000_000);
        // Segment 1 is asked, its body is dropped: no delivery is recorded for it.
        asked(d, t0 + Duration::from_secs(1), 1, 3.0);
        // Segment 2 comes after the abort: its predecessor (1) was not delivered, so there is no sample.
        assert!(asked(d, t0 + Duration::from_secs(2), 2, 3.0).is_none());
    }

    #[test]
    fn a_retry_is_no_sample_but_a_stall_signal() {
        let d = "abr-unit-retry";
        let t0 = Instant::now();
        start(d);
        asked(d, t0, 0, 3.0);
        delivered(d, 0, t0, 1_000_000);
        assert!(asked(d, t0 + Duration::from_secs(1), 1, 3.0).is_some());
        // Segment 1's body reached the device, then the same index is asked again: no sample, and it is counted as a stall signal.
        delivered(d, 1, t0 + Duration::from_millis(1500), 1_000_000);
        assert!(asked(d, t0 + Duration::from_secs(2), 1, 3.0).is_none());
        assert_eq!(DEVICES.lock().unwrap().get(d).map(|x| x.retries), Some(1));
    }

    #[test]
    fn a_segment_asked_again_before_its_body_is_no_stall_signal() {
        let d = "abr-unit-late-server";
        let t0 = Instant::now();
        start(d);
        asked(d, t0, 0, 3.0);
        delivered(d, 0, t0, 1_000_000);
        asked(d, t0 + Duration::from_secs(1), 1, 3.0);
        // Segment 1's body never started (the server was late producing it): asking it again is no stall signal, no sample.
        assert!(asked(d, t0 + Duration::from_secs(9), 1, 3.0).is_none());
        let devices = DEVICES.lock().unwrap();
        let dev = devices.get(d).unwrap();
        assert_eq!(dev.retries, 0, "a repeat before the body began is not a retry");
        assert_eq!(dev.pending, Some((1, t0 + Duration::from_secs(9))), "the repeat is the pending request");
    }

    #[test]
    fn an_interval_under_fifty_milliseconds_is_no_sample() {
        let d = "abr-unit-tiny";
        let t0 = Instant::now();
        start(d);
        asked(d, t0, 0, 3.0);
        delivered(d, 0, t0 + Duration::from_millis(990), 1_000_000);
        assert!(asked(d, t0 + Duration::from_secs(1), 1, 3.0).is_none());
    }

    #[test]
    fn a_paced_lower_bound_never_lowers_the_estimate() {
        let d = "abr-unit-paced";
        let t0 = Instant::now();
        start(d);
        report(d, t0, 0.0, false);
        asked(d, t0, 0, 3.0);
        delivered(d, 0, t0, 1_000_000);
        // A real 8 Mbit/s sample first, while the reserve is not yet known.
        assert!(asked(d, t0 + Duration::from_secs(1), 1, 3.0).is_some());
        // Now the player's reserve is at its target: its next request is paced, and gives only a lower bound (2 Mbit/s).
        requested(d, 0.0, 60.0);
        served_to(d, 60.0);
        report(d, t0 + Duration::from_secs(1), 0.0, false);
        decide(d, t0 + Duration::from_secs(1), 100_000_000, Some(3_000_000), &|_| None);
        delivered(d, 1, t0 + Duration::from_secs(1), 250_000);
        assert!(asked(d, t0 + Duration::from_secs(2), 2, 3.0).is_none(), "paced: not kept");
        let devices = DEVICES.lock().unwrap();
        let dev = devices.get(d).unwrap();
        assert_eq!(dev.measured(), Some(8e6), "the real mean is untouched by a lower bound");
        assert_eq!(dev.measured(), Some(8e6), "the estimate is not lowered by a paced request");
    }

    #[test]
    fn the_safety_cap_holds_the_rung_under_the_measured_throughput_over_the_margin() {
        let d = "abr-unit-cap";
        let t0 = Instant::now();
        start(d);
        report(d, t0, 0.0, false);
        requested(d, 0.0, 3.0);
        asked(d, t0, 0, 3.0);
        delivered(d, 0, t0, 1_000_000);
        asked(d, t0 + Duration::from_secs(1), 1, 3.0);
        // The reserve is now large: the map asks for the top, but a real 8 Mbit/s sample caps it at 8 / 1.3.
        report(d, t0 + Duration::from_secs(1), 0.0, false);
        requested(d, 0.0, 200.0);
        served_to(d, 200.0);
        // The first decision ends the startup; the map, at the reserve, decides the next.
        decide(d, t0 + Duration::from_secs(1), 100_000_000, Some(3_000_000), &|_| None);
        decide(d, t0 + Duration::from_secs(1), 100_000_000, Some(3_000_000), &|_| None);
        assert_eq!(limit(d), Some(rate(grid_index((8e6 / MARGIN) as i64))));
    }

    #[test]
    fn the_ceiling_bounds_the_rung_when_nothing_is_measured() {
        let d = "abr-unit-ceiling";
        let t0 = Instant::now();
        start(d);
        report(d, t0, 0.0, false);
        requested(d, 0.0, 100.0);
        // The first decision leaves the start rung (BBA-2's startup ends at the reservoir); the map decides the next.
        decide(d, t0, 2_000_000, None, &|_| None);
        decide(d, t0, 2_000_000, None, &|_| None);
        assert_eq!(limit(d), Some(rate(index_under(2_000_000))));
    }

    #[test]
    fn a_stall_drops_to_the_cap_and_starts_again() {
        let d = "abr-unit-stall";
        let t0 = Instant::now();
        start(d);
        report(d, t0, 0.0, false);
        requested(d, 0.0, 100.0);
        decide(d, t0, 100_000_000, Some(9_000_000), &|_| None);
        stalled(d, 3_000_000);
        assert_eq!(limit(d), Some(rate(index_under(3_000_000))));
    }

    /// The buffer of `d` is served up to `end` seconds (what the reserve counts after a delivery).
    fn served_to(d: &str, end: f64) {
        DEVICES.lock().unwrap().get_mut(d).unwrap().served = Some(end);
    }

    /// A device with `samples` (bit/s, 3 s of media each) as its real samples, its rung held at `rung`, and its reserve at
    /// `reserve` seconds for the decisions that follow.
    fn seeded(d: &str, t0: Instant, samples: &[f64], reserve: f64, rung: i64) {
        start(d);
        report(d, t0, 0.0, false);
        requested(d, 0.0, reserve);
        let mut devices = DEVICES.lock().unwrap();
        let x = devices.get_mut(d).unwrap();
        x.startup = false;
        x.rung = Some(rung);
        x.segment = 3.0;
        for &bps in samples {
            push_window(&mut x.real, bps, 3.0);
        }
        // Real samples are timestamped where `asked` records them (the fixture stands in for `asked` at `t0`).
        if !samples.is_empty() {
            x.last_real = Some(t0);
        }
    }

    #[test]
    fn an_isolated_very_low_sample_with_a_healthy_reserve_does_not_lower_the_rung() {
        let d = "abr-unit-hiccup";
        let t0 = Instant::now();
        let held = grid_index((8e6 / MARGIN) as i64);
        // Four samples at 8 Mbit/s, then one 0.6 Mbit/s hiccup (a delayed request); the reserve is 60 s, the map is at its top.
        seeded(d, t0, &[8e6, 8e6, 8e6, 8e6, 0.6e6], 60.0, held);
        decide(d, t0, 100_000_000, Some(3_000_000), &|_| None);
        assert_eq!(limit(d), Some(rate(held)), "one sample is no capacity drop: the median still says the rung holds");
    }

    #[test]
    fn a_real_drop_with_consecutive_low_samples_lowers_the_rung_before_the_reserve_runs_out() {
        let d = "abr-unit-drop";
        let t0 = Instant::now();
        let held = grid_index((8e6 / MARGIN) as i64);
        seeded(d, t0, &[8e6, 0.6e6, 0.6e6, 0.6e6, 0.6e6], 60.0, held);
        decide(d, t0, 100_000_000, Some(3_000_000), &|_| None);
        assert_eq!(limit(d), Some(rate(grid_index((0.6e6 / MARGIN) as i64))), "the median of the last five is 0.6 Mbit/s");
    }

    #[test]
    fn under_the_reservoir_the_rung_falls_to_what_the_link_sustains() {
        let t0 = Instant::now();
        let held = grid_index((8e6 / MARGIN) as i64);
        // The link carries the held rung: under the reservoir the stream holds it, and the buffer refills.
        let d = "abr-unit-reservoir-holds";
        seeded(d, t0, &[8e6, 8e6, 8e6, 8e6, 8e6], 10.0, held);
        decide(d, t0, 100_000_000, Some(3_000_000), &|_| None);
        assert_eq!(limit(d), Some(rate(held)));
        // The link does not: the stream falls to the rung it sustains (not the floor the map gives below the reservoir).
        let d = "abr-unit-reservoir-falls";
        seeded(d, t0, &[0.6e6, 0.6e6, 0.6e6, 0.6e6, 0.6e6], 10.0, held);
        decide(d, t0, 100_000_000, Some(3_000_000), &|_| None);
        assert_eq!(limit(d), Some(rate(grid_index((0.6e6 / MARGIN) as i64))));
    }

    #[test]
    fn a_capacity_drop_with_no_median_yet_is_not_acted_on() {
        let d = "abr-unit-nomedian";
        let t0 = Instant::now();
        let held = grid_index((8e6 / MARGIN) as i64);
        // Two samples only: no median, so one low sample cannot lower the rung.
        seeded(d, t0, &[8e6, 0.6e6], 60.0, held);
        decide(d, t0, 100_000_000, Some(3_000_000), &|_| None);
        assert_eq!(limit(d), Some(rate(held)));
    }
}

#[cfg(test)]
mod sim {
    use super::*;

    const DT: f64 = 0.05;
    /// The request's round trip, seconds: a request waits this long for the body, and the next request follows the last byte by
    /// the same (about 50 ms on 4G through the Traefik hop, per direction).
    const LATENCY: f64 = 0.05;
    /// A copy's restart after its first rung change, seconds: the session ends and the player retries.
    const COPY_RESTART: f64 = COPY_RESTART_S;
    /// Media seconds from the start (or a seek) within which a stall counts as startup, not steady playback.
    pub const STARTUP_WINDOW: f64 = 20.0;
    /// The reserve at which a progressive stream moves to 6 s segments, seconds.
    pub const BIG_RESERVE: f64 = 20.0;

    /// How a stream's segments are sized.
    #[derive(Clone, Copy, Debug)]
    pub enum Policy {
        /// Every segment is this many seconds.
        Fixed(f64),
        /// 1, 1, 2, 2 s from the start or a seek (six media seconds), then 3 s, then 6 s once the reserve holds `BIG_RESERVE`.
        Progressive,
    }

    impl From<f64> for Policy {
        fn from(seconds: f64) -> Self {
            Policy::Fixed(seconds)
        }
    }

    impl Policy {
        pub fn name(self) -> String {
            match self {
                Policy::Fixed(d) => format!("{d}s"),
                Policy::Progressive => "progressive".to_owned(),
            }
        }
    }

    /// The duration of the segment starting `from_origin` media seconds after the stream's origin, with `reserve` seconds held.
    pub fn duration(policy: Policy, from_origin: f64, reserve: f64) -> f64 {
        match policy {
            Policy::Fixed(d) => d,
            Policy::Progressive => {
                if from_origin < 2.0 {
                    1.0
                } else if from_origin < 6.0 {
                    2.0
                } else if reserve >= BIG_RESERVE {
                    6.0
                } else {
                    3.0
                }
            }
        }
    }

    /// The key of the segment starting at media second `start`: its index for fixed segments (as the controller counts them),
    /// the media position in milliseconds otherwise. It draws the segment's size (`vbr`).
    fn segment_key(policy: Policy, start: f64) -> i64 {
        match policy {
            Policy::Fixed(d) => (start / d + 1e-9).floor() as i64,
            Policy::Progressive => (start * 1000.0).round() as i64,
        }
    }

    /// The media a keyframe per segment costs, in seconds of the rung's rate: a segment of `d` s carries `d + key_penalty()` s
    /// of bits, since a shorter GOP spends more of its bits on keyframes (+10 % at 1 s, +5 % at 2 s, +3 % at 3 s, +1.7 % at 6 s
    /// for 0.1). Assumed, not measured (`ABR_KEY_PENALTY`); 0 is the model before segment schedules were added.
    pub fn key_penalty() -> f64 {
        static PENALTY: LazyLock<f64> =
            LazyLock::new(|| std::env::var("ABR_KEY_PENALTY").ok().and_then(|v| v.parse().ok()).unwrap_or(0.1));
        *PENALTY
    }

    pub struct Run {
        pub stalled: f64,
        /// The part of `stalled` within the startup window of the play (or of a seek).
        pub early: f64,
        pub stall_events: usize,
        pub longest_stall: f64,
        pub efficiency: f64,
        pub changes: usize,
        pub min_reserve: f64,
        pub final_rate: i64,
        /// Stall starts and rung changes, with their time and buffer.
        pub trace: Vec<String>,
        /// The stalled seconds of a constant floor rung on the same link (the old reference).
        pub floor_stalled: f64,
        /// The best schedule with the link known in advance, for the media this run played (None after a seek).
        pub oracle: Option<Oracle>,
        /// The mean of the real samples the controller kept, bit/s (0 without one), and their count.
        pub sample_mean: f64,
        pub sample_count: usize,
        /// The mean of the write-side estimate (bytes over the server's write time, which the send queue falsifies), bit/s:
        /// for comparison only, never a sample.
        pub write_mean: f64,
        /// The media seconds played.
        pub played: f64,
        /// The shares of playing time the rung is above the link, and under half of it.
        pub above_link: f64,
        pub below_half: f64,
        /// The mean of |ln(rung / (link / 1.3))| over playing time: how far the rung sits from the margin-bound rate.
        pub log_error: f64,
        /// The duration of every segment asked, seconds.
        pub durations: Vec<f64>,
        /// The time-averaged rung while playing, bit/s, and the number of up-moves made.
        pub mean_rung: f64,
        pub ups: usize,
        /// The requested rung of every segment, bit/s, in request order (`durations` pairs with it).
        pub rungs: Vec<f64>,
        /// The wall time of the first playback, seconds (NaN if it never played).
        pub startup: f64,
    }

    /// The true oracle's answer: the stall no schedule on this link avoids (up to its approximation, see `true_oracle`), its
    /// startup part, and the mean rate of its schedule, bit/s.
    pub struct Oracle {
        pub stalled: f64,
        pub early: f64,
        pub mean_rate: f64,
        /// The bits its schedule delivers in all (real sizes), and the wall time of its last byte, seconds.
        pub bits: f64,
        pub end: f64,
        /// The wall time before the first play, and the media played by `end`: `end = startup + stalled + consumed`.
        pub startup: f64,
        pub consumed: f64,
    }

    /// A seek: at `t` seconds the player jumps to `to` seconds on the file: the buffer is emptied and the download dropped.
    /// The wait for the new position counts as a stall.
    pub type Seek = (f64, f64);

    /// The proxy's absorption, bytes (`ABR_ABSORB`, default 0).
    pub fn absorb() -> f64 {
        std::env::var("ABR_ABSORB").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0)
    }

    /// Segment `key`'s size relative to its rung's: lognormal with sigma 0.3 (about ±30 %), a deterministic draw per key.
    fn vbr(key: i64) -> f64 {
        let mut rng = Rng::new(key as u64 + 1);
        let (u1, u2) = (rng.unit().max(1e-12), rng.unit());
        let z = (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos();
        (0.3 * z).exp()
    }

    /// A size hook: the bits factor of the segment starting at media `start`, `d` seconds long, at `rate` bit/s (1 = expected size).
    pub(crate) type SizeHook = Box<dyn Fn(f64, f64, f64) -> f64>;

    thread_local! {
        /// Set by the trace harness (`traces`) for the sessions it plays on this thread; None keeps the lognormal draw.
        pub(crate) static SIZE_HOOK: std::cell::RefCell<Option<SizeHook>> = const { std::cell::RefCell::new(None) };
    }

    /// The size factor of the segment starting at `start`, `d` seconds long, coded at `rate` bit/s.
    fn segment_factor(policy: Policy, start: f64, d: f64, rate: f64) -> f64 {
        SIZE_HOOK.with(|h| match h.borrow().as_ref() {
            Some(hook) => hook(start, d, rate),
            None => vbr(segment_key(policy, start)),
        })
    }

    struct Download {
        index: i64,
        end: f64,
        bits: f64,
        left: f64,
        /// The encoder's cold start still to wait, before the body.
        encode: f64,
        delay: f64,
        at: f64,
        /// The seconds the absorbed bytes take at the link when the request starts.
        absorbed: f64,
    }

    /// Plays `seconds` of a stream against `link(t)` in bit/s, with the client's max `ceiling_at(t)` (bit/s), the stall cap
    /// `cap` the stream starts at, the player's buffer `target` in seconds, the segment `policy` and an optional seek.
    /// Prints nothing: the caller reports. Rebuffering counts from the first playback.
    fn run_inner(
        name: &str,
        seconds: f64,
        cap: i64,
        ceiling_at: &dyn Fn(f64) -> i64,
        target: f64,
        policy: Policy,
        link: &dyn Fn(f64) -> f64,
        seek: Option<Seek>,
        fixed: Option<i64>,
        copy: bool,
    ) -> Run {
        static RUN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let device = format!("sim-{name}-{}", RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
        let t0 = Instant::now();
        let at = |t: f64| t0 + Duration::from_secs_f64(t);
        let ctl = controller();
        ctl.start(&device);
        let (mut t, mut position, mut buffered) = (0.0f64, 0.0f64, 0.0f64);
        // The media second the stream (or the last seek) starts at: the startup window counts from it.
        let mut origin = 0.0f64;
        let (mut next_index, mut stalled_s, mut early_s, mut last_report) = (0i64, 0.0f64, 0.0f64, -10.0f64);
        let mut download: Option<Download> = None;
        // The request for the next segment waits for the client to have the last one.
        let mut next_at = 0.0f64;
        // A copy cannot switch in place: its first rung change restarts the stream.
        let mut copy_left = copy;
        // An in-place change's convergence: (rate held, rate asked, the segments past the change).
        let mut converge: Option<(f64, f64, usize)> = None;
        let (mut rate_sum, mut link_sum, mut changes, mut last_rate) = (0.0f64, 0.0f64, 0usize, 0i64);
        let mut ups = 0usize;
        let (mut sample_sum, mut sample_count) = (0.0f64, 0usize);
        let (mut write_sum, mut write_count) = (0.0f64, 0usize);
        let (mut playing_s, mut above_s, mut below_half_s, mut log_sum) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        let mut durations: Vec<f64> = Vec::new();
        let mut rungs: Vec<f64> = Vec::new();
        let mut min_reserve = f64::MAX;
        let (mut playing, mut started) = (false, false);
        let mut first_play: Option<f64> = None;
        let (mut stall_events, mut longest, mut in_stall, mut stall_len) = (0usize, 0.0f64, false, 0.0f64);
        let mut trace: Vec<String> = Vec::new();
        let mut seek = seek;
        while t < seconds {
            if let Some((when, to)) = seek
                && t >= when
            {
                seek = None;
                download = None;
                position = to;
                buffered = to;
                origin = to;
                // The next index is not the last one's successor: no sample is taken across the seek.
                next_index += 1000;
                ctl.requested(&device, to, to + 1.0);
                ctl.report(&device, at(t), position, false);
                last_report = t;
            }
            if download.is_none() && buffered - position < target && t >= next_at {
                let index = next_index;
                let start = buffered;
                let d = duration(policy, start - origin, buffered - position);
                durations.push(d);
                let r = match fixed {
                    Some(r) => r,
                    None => {
                        let now = at(t);
                        if let Some(sample) = ctl.asked(&device, now, index, d) {
                            sample_sum += sample.bps;
                            sample_count += 1;
                        }
                        ctl.requested(&device, start, start + d);
                        // The switch's cost: a copy's first change restarts it, a transcode's is free in place.
                        let switch = if copy_left { COPY_RESTART } else { IN_PLACE_S };
                        ctl.decide(&device, now, ceiling_at(t), Some(cap), switch);
                        ctl.limit(&device).unwrap_or(ceiling_at(t)).min(ceiling_at(t))
                    }
                };
                // A rung change restarts the encoder (`encode_start`); a copy's first one restarts the stream (`COPY_RESTART`).
                let encode = if r != last_rate && last_rate != 0 && copy_left {
                    copy_left = false;
                    COPY_RESTART
                } else {
                    0.0
                };
                trace.push(format!("t={t:.1} request seg {index} rung {:.2} Mbit/s, held {:.1} s", r as f64 / 1e6, buffered - position));
                rungs.push(r as f64);
                if r != last_rate {
                    changes += 1;
                    if r > last_rate {
                        ups += 1;
                    }
                    trace.push(format!("t={t:.1} rung {:.2} Mbit/s, held {:.1} s", r as f64 / 1e6, buffered - position));
                    if last_rate != 0 && !copy {
                        converge = Some((last_rate as f64, r as f64, 0));
                    }
                    last_rate = r;
                }
                // The rate the segment carries: an in-place change converges over `CONVERGE`, a restart's segments are the rung's.
                let effective = match converge {
                    Some((from, to, k)) => from + (to - from) * CONVERGE[k],
                    None => r as f64,
                };
                converge = match converge {
                    Some((from, to, k)) if k + 1 < CONVERGE.len() => Some((from, to, k + 1)),
                    _ => None,
                };
                // The bits: the rung's rate over the segment's media plus its keyframe's share, times the segment's size draw.
                let bits = effective * (d + key_penalty()) * segment_factor(policy, start, d, effective);
                download = Some(Download {
                    index,
                    end: start + d,
                    bits,
                    left: bits,
                    encode,
                    delay: LATENCY,
                    at: t,
                    absorbed: absorb() * 8.0 / link(t),
                });
            }
            if let Some(mut dl) = download.take() {
                if dl.encode > 0.0 {
                    // Before the body: the server's clock starts at the first body byte, so it restarts here.
                    dl.encode -= DT;
                    dl.at = t;
                } else if dl.delay > 0.0 {
                    dl.delay -= DT;
                } else {
                    dl.left -= link(t) * DT;
                }
                if dl.encode <= 0.0 && dl.delay <= 0.0 && dl.left <= 0.0 {
                    if fixed.is_none() {
                        // Measured by the next request: from the first body byte (`dl.at`) to it, the client's receive time.
                        ctl.delivered_to(&device, dl.index, dl.end, at(dl.at), (dl.bits / 8.0) as usize);
                    }
                    // The absorbed bytes are this segment's, queued ahead: the server finished writing them early, and the
                    // client has the last byte now, so its next request is not delayed by them.
                    next_at = t + LATENCY;
                    let write_s = (t - dl.absorbed - dl.at).max(DT);
                    write_sum += dl.bits / write_s;
                    write_count += 1;
                    buffered = dl.end;
                    next_index = dl.index + 1;
                } else {
                    download = Some(dl);
                }
            }
            // ExoPlayer starts at 2.5 s held, and after a rebuffer at 5 s.
            let held = buffered - position;
            if !playing && held >= if started { 5.0 } else { 2.5 } {
                playing = true;
                started = true;
                first_play.get_or_insert(t);
            }
            if playing && held <= 0.0 {
                playing = false;
            }
            if playing {
                position += DT;
                playing_s += DT;
                rate_sum += last_rate as f64 * DT;
                let l = link(t);
                link_sum += l * DT;
                if last_rate > 0 {
                    let r = last_rate as f64;
                    if r > l {
                        above_s += DT;
                    }
                    if r < l / 2.0 {
                        below_half_s += DT;
                    }
                    if l > 0.0 {
                        log_sum += (r / (l / 1.3)).ln().abs() * DT;
                    }
                }
                if t > 20.0 {
                    min_reserve = min_reserve.min(buffered - position);
                }
                if in_stall {
                    longest = longest.max(stall_len);
                    in_stall = false;
                }
            } else if started {
                stalled_s += DT;
                if position - origin < STARTUP_WINDOW {
                    early_s += DT;
                }
                if !in_stall {
                    in_stall = true;
                    stall_events += 1;
                    stall_len = 0.0;
                    trace.push(format!("t={t:.1} STALL, held {:.1} s, rung {:.2} Mbit/s", buffered - position, last_rate as f64 / 1e6));
                }
                stall_len += DT;
            }
            if t - last_report >= 10.0 {
                ctl.report(&device, at(t), position, false);
                last_report = t;
            }
            t += DT;
        }
        if in_stall {
            longest = longest.max(stall_len);
        }
        ctl.end(&device);
        Run {
            stalled: stalled_s,
            early: early_s,
            stall_events,
            longest_stall: longest,
            efficiency: rate_sum / link_sum,
            changes,
            min_reserve,
            final_rate: last_rate,
            trace,
            floor_stalled: 0.0,
            oracle: None,
            sample_mean: if sample_count > 0 { sample_sum / sample_count as f64 } else { 0.0 },
            sample_count,
            write_mean: if write_count > 0 { write_sum / write_count as f64 } else { 0.0 },
            played: position,
            above_link: if playing_s > 0.0 { above_s / playing_s } else { 0.0 },
            below_half: if playing_s > 0.0 { below_half_s / playing_s } else { 0.0 },
            log_error: if playing_s > 0.0 { log_sum / playing_s } else { 0.0 },
            durations,
            mean_rung: if playing_s > 0.0 { rate_sum / playing_s } else { 0.0 },
            ups,
            rungs,
            startup: first_play.unwrap_or(f64::NAN),
        }
    }

    /// Playback state for the oracle: 0 not started, 1 playing, 2 stalled.
    #[derive(Clone, Copy)]
    struct St {
        /// Stall so far, seconds (the objective), and its startup part.
        stall: f64,
        early: f64,
        /// Bit/s times media seconds so far (the quality, compared at the same media position).
        rate: f64,
        /// The bits actually delivered so far (keyframes and the segment's size draw included).
        bits: f64,
        /// The wall time of the state, seconds (the last byte received, or the request).
        t: f64,
        /// The media held past the position, seconds.
        b: f64,
        /// The wall time before the first play (not started), seconds: the oracle's objective counts it with the stall.
        start: f64,
        /// The media downloaded so far, seconds.
        dl: f64,
    }

    /// Plays `dt` seconds from `st` in `mode`: a playing player's buffer drains (a stall starts when it is empty), a stalled one
    /// stalls, a player that has not started waits.
    fn play(st: &mut St, mode: &mut u8, dt: f64, early: bool) {
        if dt <= 0.0 {
            return;
        }
        let stall = match *mode {
            1 if st.b >= dt => {
                st.b -= dt;
                0.0
            }
            1 => {
                let s = dt - st.b;
                st.b = 0.0;
                *mode = 2;
                s
            }
            2 => dt,
            0 => {
                st.start += dt;
                0.0
            }
            _ => 0.0,
        };
        st.stall += stall;
        if early {
            st.early += stall;
        }
    }

    /// The link's bits from time 0 on a grid of `DT`: the oracle reads its download times off it.
    struct Cumulative(Vec<f64>);

    impl Cumulative {
        fn new(link: &dyn Fn(f64) -> f64, horizon: f64) -> Self {
            let n = (horizon / DT).ceil() as usize + 2;
            let mut c = Vec::with_capacity(n);
            let mut sum = 0.0;
            for i in 0..n {
                c.push(sum);
                sum += link(i as f64 * DT) * DT;
            }
            Cumulative(c)
        }

        fn at(&self, t: f64) -> f64 {
            let x = (t / DT).max(0.0);
            let i = (x.floor() as usize).min(self.0.len() - 2);
            self.0[i] + (x - i as f64) * (self.0[i + 1] - self.0[i])
        }

        /// The time at which `bits` have been received from time 0; None past the grid.
        fn finish(&self, bits: f64) -> Option<f64> {
            let c = &self.0;
            if bits > *c.last()? {
                return None;
            }
            let j = c.partition_point(|&v| v <= bits).clamp(1, c.len() - 1);
            let i = j - 1;
            let span = c[j] - c[i];
            let frac = if span > 0.0 { (bits - c[i]) / span } else { 0.0 };
            Some((i as f64 + frac) * DT)
        }
    }

    /// The decision ladder the oracle picks from: every `DECISION_STRIDE`-th rung up to `max_bps`, and the top one.
    fn ladder(max_bps: f64) -> Vec<i64> {
        let top = index_under(max_bps as i64);
        (0..=top).filter(|k| k % DECISION_STRIDE == 0 || *k == top).map(rate).collect()
    }

    /// Keeps `cand` in `slot` when it is better: less stall, then more rate at the same media position, then earlier.
    fn offer(slot: &mut Option<St>, cand: St) {
        let better = match slot {
            None => true,
            Some(o) => {
                let (c, w) = (cand.stall + cand.start, o.stall + o.start);
                c < w - 1e-9
                    || ((c - w).abs() <= 1e-9
                        && (cand.rate > o.rate + 1e-9 || ((cand.rate - o.rate).abs() <= 1e-9 && cand.t < o.t)))
            }
        };
        if better {
            *slot = Some(cand);
        }
    }

    /// The true oracle: the least stall any schedule can achieve on this link, knowing the link in advance (not the segments'
    /// sizes: each segment is drawn at its expected size, `vbr` 1), for `media_end` seconds of media from the start,
    /// found by dynamic programming over media position (whole seconds), buffer (0.25 s buckets) and playback mode. It is run
    /// under the same rules as the controller's run: the same segment `policy`, keyframe penalty, size draws, request latency,
    /// pacing at `target`, startup at 2.5 s and resume at 5 s, the decision ladder under the client's max at each request. An
    /// in-place switch is free here, and its convergence is not modelled: the oracle is optimistic on switches, so an avoidable
    /// stall measured against it is an upper bound. A copy's restart is not charged either. Each state keeps one best path per
    /// cell (less stall, then more rate, then earlier), so this is a near-optimal reference, not a proven optimum.
    pub fn true_oracle(policy: Policy, media_end: f64, target: f64, ceiling_at: &dyn Fn(f64) -> i64, link: &dyn Fn(f64) -> f64) -> Oracle {
        let horizon = 4.0 * media_end + 1200.0;
        let cum = Cumulative::new(link, horizon);
        let peak = (0..horizon as usize).map(|s| link(s as f64)).fold(0.0, f64::max);
        let rungs = ladder(2.0 * peak.max(rate(0) as f64));
        let play_to = media_end.ceil() as usize;
        let bmax = ((target + 8.0) * 4.0).ceil() as usize;
        let cell = |b: f64, mode: u8| ((b * 4.0).round().clamp(0.0, bmax as f64) as usize) * 3 + mode as usize;
        // Layers of the media ahead: a segment is at most 6 s, so eight layers hold every state in flight.
        let mut layers: Vec<Vec<Option<St>>> = vec![vec![None; (bmax + 1) * 3]; 8];
        layers[0][cell(0.0, 0)] = Some(St { stall: 0.0, early: 0.0, rate: 0.0, bits: 0.0, t: 0.0, b: 0.0, start: 0.0, dl: 0.0 });
        let mut best: Option<St> = None;
        for k in 0..play_to {
            let cells = std::mem::replace(&mut layers[k % 8], vec![None; (bmax + 1) * 3]);
            let media = k as f64;
            let early = media < STARTUP_WINDOW;
            for (index, st) in cells.iter().enumerate() {
                let Some(st) = st else { continue };
                let mut mode = (index % 3) as u8;
                let mut st = *st;
                // The request follows the last byte by the latency, then waits for the buffer to drop to the target.
                st.t += LATENCY;
                play(&mut st, &mut mode, LATENCY, early);
                if mode == 1 && st.b > target {
                    let wait = st.b - target;
                    st.t += wait;
                    play(&mut st, &mut mode, wait, early);
                }
                let request = st.t;
                let ceiling = ceiling_at(request);
                let d = duration(policy, media, st.b);
                for &r in rungs.iter().filter(|&&r| r <= ceiling).chain(std::iter::once(&rate(0))) {
                    let bits = r as f64 * (d + key_penalty()) * segment_factor(policy, media, d, r as f64);
                    let Some(finish) = cum.finish(cum.at(request + LATENCY) + bits) else { continue };
                    let mut next = st;
                    let mut next_mode = mode;
                    play(&mut next, &mut next_mode, finish - request, early);
                    next.t = finish;
                    next.b += d;
                    next.dl += d;
                    if (next_mode == 0 && next.b >= 2.5) || (next_mode == 2 && next.b >= 5.0) {
                        next_mode = 1;
                    }
                    next.rate += r as f64 * d;
                    next.bits += bits;
                    let to = k + d.round() as usize;
                    if to >= play_to {
                        offer(&mut best, next);
                    } else {
                        offer(&mut layers[to % 8][cell(next.b, next_mode)], next);
                    }
                }
            }
        }
        match best {
            Some(b) => Oracle {
                stalled: b.stall,
                early: b.early,
                mean_rate: b.rate / media_end,
                bits: b.bits,
                end: b.t,
                startup: b.start,
                consumed: b.dl - b.b,
            },
            None => Oracle { stalled: f64::INFINITY, early: f64::INFINITY, mean_rate: 0.0, bits: 0.0, end: 0.0, startup: 0.0, consumed: 0.0 },
        }
    }

    /// Plays the stream under the controller, the floor-rung reference on the same link, and the true oracle.
    pub fn run_full(
        name: &str,
        seconds: f64,
        cap: i64,
        ceiling_at: &dyn Fn(f64) -> i64,
        target: f64,
        policy: impl Into<Policy>,
        link: &dyn Fn(f64) -> f64,
        seek: Option<Seek>,
    ) -> Run {
        run_full_as(name, seconds, cap, ceiling_at, target, policy, link, seek, false)
    }

    /// `run_full`, as a copy when `copy` says so.
    pub fn run_full_as(
        name: &str,
        seconds: f64,
        cap: i64,
        ceiling_at: &dyn Fn(f64) -> i64,
        target: f64,
        policy: impl Into<Policy>,
        link: &dyn Fn(f64) -> f64,
        seek: Option<Seek>,
        copy: bool,
    ) -> Run {
        let policy = policy.into();
        let mut r = run_inner(name, seconds, cap, ceiling_at, target, policy, link, seek, None, copy);
        r.floor_stalled = run_inner(name, seconds, cap, ceiling_at, target, policy, link, seek, Some(rate(0)), false).stalled;
        if seek.is_none() {
            r.oracle = Some(true_oracle(policy, r.played, target, ceiling_at, link));
        }
        r
    }

    /// Prints one summary line for a run, with the proxy absorption it ran under.
    pub fn print_run(name: &str, r: &Run) {
        let (oracle, avoidable, startup, steady) = match &r.oracle {
            Some(o) => (
                format!("{:6.1} s", o.stalled),
                format!("{:6.1} s", r.stalled - o.stalled),
                format!("{:5.1}", r.early - o.early),
                format!("{:5.1}", (r.stalled - r.early) - (o.stalled - o.early)),
            ),
            None => ("n/a".into(), "n/a".into(), "n/a".into(), "n/a".into()),
        };
        println!(
            "[{}] {name:>30} K={:<8}: rebuffer {:6.1} s (startup {:5.1}, steady {:5.1}) in {:3} stalls (longest {:5.1} s); true oracle {oracle}, avoidable {avoidable} (startup {startup}, steady {steady}); floor {:6.1} s; rate/link {:4.2}, oracle rate {}, above link {:4.1} %, below half {:4.1} %, log error {:4.2}; changes {:3}, min reserve {:5.1} s, final {:.2} Mbit/s",
            controller_name(),
            absorb() as i64,
            r.stalled,
            r.early,
            r.stalled - r.early,
            r.stall_events,
            r.longest_stall,
            r.floor_stalled,
            r.efficiency,
            r.oracle.as_ref().map_or("n/a".to_owned(), |o| format!("{:4.2} Mbit/s", o.mean_rate / 1e6)),
            100.0 * r.above_link,
            100.0 * r.below_half,
            r.log_error,
            r.changes,
            r.min_reserve,
            r.final_rate as f64 / 1e6
        );
    }

    /// `run_full` with a constant client max and no seek, printed.
    pub fn run(name: &str, seconds: f64, cap: i64, ceiling: i64, target: f64, policy: impl Into<Policy>, link: &dyn Fn(f64) -> f64) -> Run {
        let r = run_full(name, seconds, cap, &|_| ceiling, target, policy, link, None);
        print_run(name, &r);
        r
    }

    /// The same stream started as a copy (HEVC or AV1 from the source): its first rung change restarts it (`COPY_RESTART`).
    pub fn run_copy(name: &str, seconds: f64, cap: i64, ceiling: i64, target: f64, policy: impl Into<Policy>, link: &dyn Fn(f64) -> f64) -> Run {
        // The device key is the name: the copy has its own, or it shares the non-copy run's state when tests run in parallel.
        let name = format!("{name} copy");
        let r = run_full_as(&name, seconds, cap, &|_| ceiling, target, policy, link, None, true);
        print_run(&name, &r);
        r
    }

    fn steady(seg: f64) {
        // Tonight: cap 3.69 Mbit/s, the link really carries about 9 Mbit/s.
        let r = run(&format!("steady-9M {seg}s"), 900.0, 3_690_000, 100_000_000, 50.0, seg, &|_| 9e6);
        assert_eq!(r.stalled, 0.0, "rebuffered {} s", r.stalled);
        // DESIGN R5: the margin binds the rates derived from real samples; a probe may exceed it for a hold, so the claim is on
        // the time average (bounded overshoot) and on the number of up-moves over the 15 minutes, which backoff bounds.
        // Owner's criterion (margin ~30 %): a rung at or under link / 1.2 is tolerated, with no rebuffer.
        assert!(r.mean_rung <= 9e6 / 1.2, "time-averaged rung {} bit/s over link / 1.2", r.mean_rung);
        assert!(r.ups <= 12, "{} up-moves in 15 min", r.ups);
    }

    fn halves(seg: f64) {
        let r = run(&format!("halves {seg}s"), 900.0, 3_690_000, 100_000_000, 50.0, seg, &|t| if t < 400.0 { 10e6 } else { 4e6 });
        assert_eq!(r.stalled, 0.0, "rebuffered {} s", r.stalled);
        // Owner's criterion: rung at or under link / 1.2 (tolerated), no rebuffer (asserted above).
        assert!(r.final_rate as f64 <= 4e6 / 1.2, "over link / 1.2: {} bit/s", r.final_rate);
    }

    fn swing(seg: f64) {
        let r = run(&format!("swing {seg}s"), 1200.0, 3_690_000, 100_000_000, 50.0, seg, &|t| 7e6 + 2.5e6 * (t / 40.0).sin());
        assert_eq!(r.stalled, 0.0, "rebuffered {} s", r.stalled);
        assert!(r.changes < 30, "{} changes", r.changes);
    }

    fn outage(seg: f64) {
        let r = run(&format!("outage {seg}s"), 900.0, 3_690_000, 100_000_000, 50.0, seg, &|t| {
            if (500.0..512.0).contains(&t) { 0.0 } else { 8e6 }
        });
        assert!(r.stalled < 1.0, "rebuffered {} s", r.stalled);
    }

    fn ceiling(seg: f64) {
        let r = run(&format!("ceiling {seg}s"), 900.0, 1_000_000, 4_000_000, 50.0, seg, &|_| 20e6);
        assert_eq!(r.stalled, 0.0, "rebuffered {} s", r.stalled);
        assert!(r.final_rate <= 4_000_000);
        assert!(r.changes < 10, "{} changes", r.changes);
    }

    fn slow(seg: f64) {
        // 3 Mbit/s rising linearly to 12 Mbit/s over 10 minutes, then held.
        let r = run(&format!("slow-3to12 {seg}s"), 1200.0, 3_000_000, 100_000_000, 50.0, seg, &|t| 3e6 + 9e6 * (t / 600.0).min(1.0));
        assert_eq!(r.stalled, 0.0, "rebuffered {} s", r.stalled);
        assert!(r.final_rate as f64 >= 0.85 * 12e6 / 1.3, "follows the link up: {} bit/s", r.final_rate);
        // Owner's criterion: rung at or under link / 1.2 (tolerated), no rebuffer (asserted above).
        assert!(r.final_rate as f64 <= 12e6 / 1.2, "over link / 1.2: {} bit/s", r.final_rate);
    }

    fn target30(seg: f64) {
        // hls.js's 30 s target: the reserve is held near 30 s, so the climb follows the link, not the 50 s default.
        let start = rate(index_under(3_690_000));
        let r = run(&format!("target30-9M {seg}s"), 900.0, 3_690_000, 100_000_000, 30.0, seg, &|_| 9e6);
        assert_eq!(r.stalled, 0.0, "rebuffered {} s", r.stalled);
        assert!(r.final_rate as f64 > 1.5 * start as f64, "climbs: {} from {} bit/s", r.final_rate, start);
        // Owner's criterion: rung at or under link / 1.2 (tolerated), no rebuffer (asserted above).
        assert!(r.final_rate as f64 <= 9e6 / 1.2, "over link / 1.2: {} bit/s", r.final_rate);
    }

    fn drop_2m(seg: f64) {
        // 9 Mbit/s, then 2 Mbit/s from 300 s to 360 s, then 9 again. Checked at 840 s: 8 min after the return.
        let r = run(&format!("drop-2M-60s {seg}s"), 840.0, 3_690_000, 100_000_000, 50.0, seg, &|t| {
            if (300.0..360.0).contains(&t) { 2e6 } else { 9e6 }
        });
        assert!(r.stalled <= 3.0, "rebuffered {} s", r.stalled);
        assert!(r.final_rate as f64 >= 0.85 * 9e6 / 1.3, "back to {} bit/s", r.final_rate);
    }

    /// The inter-request estimate (the kept real samples) against the constant link, whatever the proxy absorbs
    /// (`ABR_ABSORB` 0 and 1 MiB are the two runs).
    #[test]
    fn the_inter_request_estimate_tracks_the_link_whatever_the_send_queue() {
        for link in [2e6, 9e6] {
            let name = format!("estimate-{link}");
            let r = run_full(&name, 600.0, CAP, &|_| UNLIMITED, 50.0, 3.0, &|_| link, None);
            print_run(&name, &r);
            println!("    inter-request mean {:.2} Mbit/s ({} samples), write-side mean {:.2} Mbit/s, link {:.2}", r.sample_mean / 1e6, r.sample_count, r.write_mean / 1e6, link / 1e6);
            assert!(r.sample_count >= 10, "{} samples", r.sample_count);
            assert!((r.sample_mean - link).abs() <= 0.2 * link, "inter-request {} bit/s against the link {} bit/s", r.sample_mean, link);
        }
    }

    /// Only when the send queue holds bytes (`ABR_ABSORB` > 0): the write-side timing is off, which is why it is not a sample.
    #[test]
    fn a_write_side_estimate_is_falsified_by_the_send_queue() {
        if absorb() <= 0.0 {
            return;
        }
        let r = run_full("write-side-9M", 600.0, CAP, &|_| UNLIMITED, 50.0, 3.0, &|_| 9e6, None);
        assert!((r.write_mean - 9e6).abs() > 0.2 * 9e6, "write-side {} bit/s is not falsified", r.write_mean);
    }

    #[test]
    fn steady_link_climbs_from_the_cap_6s() {
        steady(6.0);
    }

    #[test]
    fn steady_link_climbs_from_the_cap_3s() {
        steady(3.0);
    }

    #[test]
    fn a_link_that_halves_drops_before_the_reserve_runs_out_6s() {
        halves(6.0);
    }

    #[test]
    fn a_link_that_halves_drops_before_the_reserve_runs_out_3s() {
        halves(3.0);
    }

    #[test]
    fn a_swinging_link_does_not_yo_yo_6s() {
        swing(6.0);
    }

    #[test]
    fn a_swinging_link_does_not_yo_yo_3s() {
        swing(3.0);
    }

    #[test]
    fn a_short_outage_is_absorbed_by_the_reserve_6s() {
        outage(6.0);
    }

    #[test]
    fn a_short_outage_is_absorbed_by_the_reserve_3s() {
        outage(3.0);
    }

    #[test]
    fn the_client_max_bounds_the_climb_6s() {
        ceiling(6.0);
    }

    #[test]
    fn the_client_max_bounds_the_climb_3s() {
        ceiling(3.0);
    }

    #[test]
    fn a_slowly_improving_link_is_followed_without_rebuffering_6s() {
        slow(6.0);
    }

    #[test]
    fn a_slowly_improving_link_is_followed_without_rebuffering_3s() {
        slow(3.0);
    }

    #[test]
    fn a_30s_buffer_target_climbs_without_rebuffering_6s() {
        target30(6.0);
    }

    #[test]
    fn a_30s_buffer_target_climbs_without_rebuffering_3s() {
        target30(3.0);
    }

    #[test]
    fn a_two_minute_drop_to_2_mbit_recovers_without_a_long_stall_6s() {
        drop_2m(6.0);
    }

    #[test]
    fn a_two_minute_drop_to_2_mbit_recovers_without_a_long_stall_3s() {
        drop_2m(3.0);
    }

    // ---- stress families: every run prints its summary; none asserts, so none fails the build ----

    const SEGMENTS: [f64; 2] = [3.0, 6.0];
    const CAP: i64 = 3_690_000;
    const UNLIMITED: i64 = 100_000_000;

    /// A small deterministic xorshift generator: the same seed gives the same link trace on every run.
    struct Rng(u64);

    impl Rng {
        fn new(seed: u64) -> Self {
            Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
        }

        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }

        fn unit(&mut self) -> f64 {
            (self.next() >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    /// A seeded Markov link: 120 steps of 10 s over the states 0.5..15 Mbit/s. A step stays in its state with probability
    /// 0.7, and otherwise moves one state up or down (clamped at the ends).
    fn markov_link(seed: u64) -> Vec<f64> {
        const STATES: [f64; 6] = [0.5e6, 1e6, 2e6, 4e6, 8e6, 15e6];
        let mut rng = Rng::new(seed);
        let mut i = (rng.next() % 6) as usize;
        (0..120)
            .map(|_| {
                let v = STATES[i];
                if rng.unit() >= 0.7 {
                    i = if rng.next() & 1 == 0 { (i + 1).min(5) } else { i.saturating_sub(1) };
                }
                v
            })
            .collect()
    }

    /// The p-quantile of `v` (nearest rank), sorting it.
    fn pct(v: &mut [f64], p: f64) -> f64 {
        v.sort_by(|a, b| a.total_cmp(b));
        v[((p * v.len() as f64).ceil() as usize).clamp(1, v.len()) - 1]
    }

    fn decline(seg: f64) {
        let name = format!("decline-12to1 {seg}s");
        let r = run_full(&name, 900.0, CAP, &|_| UNLIMITED, 50.0, seg, &|t| 12e6 - 11e6 * (t / 600.0).min(1.0), None);
        print_run(&name, &r);
    }

    fn deep_drop(seg: f64) {
        let name = format!("deep-drop-9to1-5min {seg}s");
        let r = run_full(&name, 1000.0, CAP, &|_| UNLIMITED, 50.0, seg, &|t| if (300.0..600.0).contains(&t) { 1e6 } else { 9e6 }, None);
        print_run(&name, &r);
    }

    fn under_floor(seg: f64) {
        let name = format!("under-floor-500k {seg}s");
        let r = run_full(&name, 900.0, CAP, &|_| UNLIMITED, 50.0, seg, &|_| 500e3, None);
        print_run(&name, &r);
    }

    fn long_outage(seg: f64, secs: f64) {
        let name = format!("outage-{secs}s {seg}s");
        let r = run_full(&name, 900.0, CAP, &|_| UNLIMITED, 50.0, seg, &move |t| if (400.0..400.0 + secs).contains(&t) { 0.0 } else { 9e6 }, None);
        print_run(&name, &r);
    }

    fn flapping(seg: f64, period: f64) {
        let name = format!("flap-9-1.5-every-{period}s {seg}s");
        let r = run_full(&name, 900.0, CAP, &|_| UNLIMITED, 50.0, seg, &move |t| if ((t / period) as i64) % 2 == 0 { 9e6 } else { 1.5e6 }, None);
        print_run(&name, &r);
    }

    fn sawtooth(seg: f64) {
        let name = format!("sawtooth-2to10-60s {seg}s");
        let r = run_full(&name, 900.0, CAP, &|_| UNLIMITED, 50.0, seg, &|t| 2e6 + 8e6 * ((t % 60.0) / 60.0), None);
        print_run(&name, &r);
    }

    fn startup_drop(seg: f64) {
        let name = format!("startup-9-then-2 {seg}s");
        let r = run_full(&name, 900.0, CAP, &|_| UNLIMITED, 50.0, seg, &|t| if t < 10.0 { 9e6 } else { 2e6 }, None);
        print_run(&name, &r);
    }

    fn seek(seg: f64) {
        let name = format!("seek-fwd-300to900 {seg}s");
        let r = run_full(&name, 1200.0, CAP, &|_| UNLIMITED, 50.0, seg, &|_| 6e6, Some((300.0, 900.0)));
        print_run(&name, &r);
        let name = format!("seek-back-300to100 {seg}s");
        let r = run_full(&name, 900.0, CAP, &|_| UNLIMITED, 50.0, seg, &|_| 6e6, Some((300.0, 100.0)));
        print_run(&name, &r);
    }

    fn client_max(seg: f64) {
        let name = format!("client-max-3M-300to600 {seg}s");
        let r = run_full(&name, 900.0, CAP, &|t| if (300.0..600.0).contains(&t) { 3_000_000 } else { UNLIMITED }, 50.0, seg, &|_| 9e6, None);
        print_run(&name, &r);
    }

    /// One seed's row of the randomized families.
    struct Row {
        seed: u64,
        stalled: f64,
        events: usize,
        efficiency: f64,
        changes: usize,
        /// Avoidable stalls against the true oracle: all, the startup part, and the steady part.
        avoidable: f64,
        avoidable_startup: f64,
        avoidable_steady: f64,
        /// Avoidable stalls against the old floor-rung reference.
        floor_avoidable: f64,
        /// The stall split: startup part, and the oracle's mean rate, bit/s, and the mean rung over it.
        stalled_startup: f64,
        mean_rate_ratio: f64,
        oracle_mean: f64,
        stall_events_f: f64,
        above_link: f64,
        below_half: f64,
        log_error: f64,
        mean_duration: f64,
    }

    fn randomized(policy: Policy, copy: bool) {
        let seeds = std::env::var("ABR_SEEDS").ok().and_then(|v| v.parse::<u64>().ok()).unwrap_or(500);
        let mut rows: Vec<Row> = Vec::new();
        for seed in 0..seeds {
            let trace = markov_link(seed);
            let r = run_full_as(
                &format!("markov-{seed} {}", policy.name()),
                1200.0,
                CAP,
                &|_| UNLIMITED,
                50.0,
                policy,
                &|t| trace[((t / 10.0) as usize).min(119)],
                None,
                copy,
            );
            let (avoidable, avoidable_startup, avoidable_steady) = match &r.oracle {
                Some(o) => (r.stalled - o.stalled, r.early - o.early, (r.stalled - r.early) - (o.stalled - o.early)),
                None => (f64::NAN, f64::NAN, f64::NAN),
            };
            let mean_duration = r.durations.iter().sum::<f64>() / r.durations.len().max(1) as f64;
            let (mean_rate_ratio, oracle_mean) = match &r.oracle {
                Some(o) if o.mean_rate > 0.0 => (r.mean_rung / o.mean_rate, o.mean_rate),
                _ => (f64::NAN, f64::NAN),
            };
            rows.push(Row {
                seed,
                stalled: r.stalled,
                events: r.stall_events,
                efficiency: r.efficiency,
                changes: r.changes,
                avoidable,
                avoidable_startup,
                avoidable_steady,
                floor_avoidable: r.stalled - r.floor_stalled,
                stalled_startup: r.early,
                mean_rate_ratio,
                oracle_mean,
                stall_events_f: r.stall_events as f64,
                above_link: r.above_link,
                below_half: r.below_half,
                log_error: r.log_error,
                mean_duration,
            });
        }
        let n = rows.len();
        let zero = rows.iter().filter(|r| r.stalled == 0.0).count();
        let col = |f: &dyn Fn(&Row) -> f64| -> Vec<f64> { rows.iter().map(f).collect() };
        let (mut reb, mut avo, mut avo_s, mut avo_t, mut floor, mut ch) =
            (col(&|r| r.stalled), col(&|r| r.avoidable), col(&|r| r.avoidable_startup), col(&|r| r.avoidable_steady), col(&|r| r.floor_avoidable), col(&|r| r.changes as f64));
        let (mut above, mut below, mut logs, mut dur) = (col(&|r| r.above_link), col(&|r| r.below_half), col(&|r| r.log_error), col(&|r| r.mean_duration));
        let (mut st_s, mut st_t, mut ratio, mut events) = (col(&|r| r.stalled_startup), col(&|r| r.stalled - r.stalled_startup), col(&|r| r.mean_rate_ratio), col(&|r| r.stall_events_f));
        let mut stall_max = col(&|r| r.stalled);
        let mut st_max = col(&|r| r.stalled_startup);
        let mut st_t_max = col(&|r| r.stalled - r.stalled_startup);
        println!(
            "[{}] randomized markov {} {}: {n} seeds x 1200 s: zero-rebuffer {zero}/{n} ({:.1} %); rebuffer p50 {:.1} s, p95 {:.1} s, max {:.1} s",
            controller_name(),
            policy.name(),
            if copy { "copy-start" } else { "in-place" },
            100.0 * zero as f64 / n as f64,
            pct(&mut reb, 0.5),
            pct(&mut reb, 0.95),
            pct(&mut reb, 1.0),
        );
        println!(
            "  [{}] TRUE-oracle avoidable: p50 {:.1} s, p95 {:.1} s, max {:.1} s; startup p95 {:.1} s, steady p50 {:.1} s, p95 {:.1} s, max {:.1} s; floor-ref avoidable p95 {:.1} s",
            controller_name(),
            pct(&mut avo, 0.5),
            pct(&mut avo, 0.95),
            pct(&mut avo, 1.0),
            pct(&mut avo_s, 0.95),
            pct(&mut avo_t, 0.5),
            pct(&mut avo_t, 0.95),
            pct(&mut avo_t, 1.0),
            pct(&mut floor, 0.95),
        );
        println!(
            "  [{}] follows the road: above link p50 {:.1} %, below half p50 {:.1} %, log error p50 {:.2}; changes p95 {:.0}; mean segment {:.2} s",
            controller_name(),
            100.0 * pct(&mut above, 0.5),
            100.0 * pct(&mut below, 0.5),
            pct(&mut logs, 0.5),
            pct(&mut ch, 0.95),
            pct(&mut dur, 0.5),
        );
        println!(
            "  [{}] SPLIT {} {}: rebuffer startup p50 {:.1} s, p95 {:.1} s, max {:.1} s; steady p50 {:.1} s, p95 {:.1} s, max {:.1} s; stall events p50 {:.0}; mean rate/oracle p05 {:.2}, p50 {:.2}, p95 {:.2}; oracle mean p50 {:.2} Mbit/s",
            controller_name(),
            policy.name(),
            if copy { "copy-start" } else { "in-place" },
            pct(&mut st_s, 0.5),
            pct(&mut st_s, 0.95),
            pct(&mut st_max, 1.0),
            pct(&mut st_t, 0.5),
            pct(&mut st_t, 0.95),
            pct(&mut st_t_max, 1.0),
            pct(&mut events, 0.5),
            pct(&mut ratio.clone(), 0.05),
            pct(&mut ratio, 0.5),
            pct(&mut ratio.clone(), 0.95),
            pct(&mut col(&|r| r.oracle_mean / 1e6), 0.5),
        );
        let _ = pct(&mut stall_max, 1.0);
        rows.sort_by(|a, b| b.avoidable.total_cmp(&a.avoidable).then(b.stalled.total_cmp(&a.stalled)).then(a.seed.cmp(&b.seed)));
        for row in rows.iter().take(5) {
            let trace = markov_link(row.seed);
            let mean = trace.iter().sum::<f64>() / trace.len() as f64 / 1e6;
            let floor = 100.0 * trace.iter().filter(|v| **v < 0.7e6).count() as f64 / trace.len() as f64;
            let head: Vec<String> = trace.iter().take(12).map(|v| format!("{:.1}", v / 1e6)).collect();
            println!(
                "  worst avoidable seed {:>3} {}: avoidable {:6.1} s (startup {:5.1}, steady {:6.1}; controller {:6.1} s in {:3} stalls), rate/link {:4.2}, changes {:3}, link mean {mean:.2} Mbit/s, below 0.7 Mbit/s {floor:.0} % of the time, first 12 states (Mbit/s, 10 s each): {}",
                row.seed,
                policy.name(),
                row.avoidable,
                row.avoidable_startup,
                row.avoidable_steady,
                row.stalled,
                row.events,
                row.efficiency,
                row.changes,
                head.join(" ")
            );
        }
    }

    #[test]
    fn stress_gradual_decline_12_to_1_mbit() {
        for seg in SEGMENTS {
            decline(seg);
        }
    }

    #[test]
    fn stress_deep_drop_9_to_1_mbit_for_5_min() {
        for seg in SEGMENTS {
            deep_drop(seg);
        }
    }

    #[test]
    fn stress_under_the_floor_500_kbit() {
        for seg in SEGMENTS {
            under_floor(seg);
        }
    }

    #[test]
    fn stress_long_outages_from_9_mbit() {
        for seg in SEGMENTS {
            for secs in [30.0, 60.0, 90.0] {
                long_outage(seg, secs);
            }
        }
    }

    #[test]
    fn stress_fast_flapping_9_and_1_5_mbit() {
        for seg in SEGMENTS {
            for period in [5.0, 20.0, 60.0] {
                flapping(seg, period);
            }
        }
    }

    #[test]
    fn stress_sawtooth_2_to_10_mbit() {
        for seg in SEGMENTS {
            sawtooth(seg);
        }
    }

    #[test]
    fn stress_drop_at_startup_9_then_2_mbit() {
        for seg in SEGMENTS {
            startup_drop(seg);
        }
    }

    #[test]
    fn stress_seeks_on_6_mbit() {
        for seg in SEGMENTS {
            seek(seg);
        }
    }

    #[test]
    fn stress_client_max_lowered_then_raised() {
        for seg in SEGMENTS {
            client_max(seg);
        }
    }

    /// The segment schedules compared on the same Markov seeds: fixed 1, 2, 3 and 6 s, and the progressive one.
    /// On a constant link the oracle never stalls and never averages above the link (its schedule's rate, over the media
    /// it plays, is at most the link's, up to the buffer left at the end and the startup: 5 %).
    #[test]
    fn the_true_oracle_on_a_constant_link_never_averages_above_it() {
        for link in [2e6, 9e6] {
            let o = true_oracle(Policy::Fixed(3.0), 300.0, 50.0, &|_| UNLIMITED, &|_| link);
            assert!(o.stalled < 1e-6, "oracle stalled {} s on {link} bit/s", o.stalled);
            // The nominal rate of the rungs overstates a VBR schedule (its light segments take the high rungs): the bits it
            // really delivers, over the media it plays, are the rate to test against the link.
            let real = o.bits / o.consumed;
            println!("oracle on {link} bit/s: nominal mean {} bit/s, real bits {real} bit/s over {} s read", o.mean_rate, o.consumed);
            assert!(real <= 1.05 * link, "oracle delivers {real} bit/s of real bits per media second read, above the link {link}");
            assert!(o.mean_rate >= 0.5 * link, "oracle mean {} bit/s far under the link {link}", o.mean_rate);
        }
    }

    #[test]
    fn stress_segment_schedules_on_markov_links() {
        for policy in [Policy::Fixed(1.0), Policy::Fixed(2.0), Policy::Fixed(3.0), Policy::Fixed(6.0), Policy::Progressive] {
            randomized(policy, false);
        }
    }

    #[test]
    fn stress_randomized_markov_links() {
        for seg in SEGMENTS {
            randomized(seg.into(), false);
        }
    }

    #[test]
    fn stress_randomized_markov_links_copy_start() {
        for seg in SEGMENTS {
            randomized(seg.into(), true);
        }
    }

    #[test]
    fn copy_start_steady_6s() {
        copy_steady(6.0);
    }

    #[test]
    fn copy_start_steady_3s() {
        copy_steady(3.0);
    }

    #[test]
    fn copy_start_halves_6s() {
        copy_halves(6.0);
    }

    #[test]
    fn copy_start_halves_3s() {
        copy_halves(3.0);
    }

    #[test]
    fn copy_start_deep_drop_6s() {
        copy_deep_drop(6.0);
    }

    #[test]
    fn copy_start_deep_drop_3s() {
        copy_deep_drop(3.0);
    }

    /// A copy-start stream at a steady link: one restart at most, then steady rungs.
    fn copy_steady(seg: f64) {
        let r = run_copy(&format!("steady-9M {seg}s"), 900.0, 3_690_000, 100_000_000, 50.0, seg, &|_| 9e6);
        assert!(r.stalled <= COPY_RESTART + 1.0, "rebuffered {} s", r.stalled);
        assert!(r.changes <= 9, "{} changes", r.changes);
    }

    /// A copy-start stream through the halving: one restart at most, then the step down.
    fn copy_halves(seg: f64) {
        let r = run_copy(&format!("halves {seg}s"), 900.0, 3_690_000, 100_000_000, 50.0, seg, &|t| if t < 400.0 { 10e6 } else { 4e6 });
        assert!(r.stalled <= COPY_RESTART + 1.0, "rebuffered {} s", r.stalled);
        assert!(r.changes <= 9, "{} changes", r.changes);
    }

    /// A copy-start stream through the five-minute drop to 1 Mbit/s.
    fn copy_deep_drop(seg: f64) {
        let name = format!("deep-drop-9to1-5min {seg}s");
        let r = run_copy(&name, 1000.0, CAP, UNLIMITED, 50.0, seg, &|t| if (300.0..600.0).contains(&t) { 1e6 } else { 9e6 });
        assert!(r.stalled <= COPY_RESTART + 1.0, "rebuffered {} s", r.stalled);
    }

    #[test]
    fn diag_traces_of_the_deep_drop_and_a_worst_seed() {
        for seg in SEGMENTS {
            let name = format!("diag-deep-drop {seg}s");
            let r = run_full(&name, 1000.0, CAP, &|_| UNLIMITED, 50.0, seg, &|t| if (300.0..600.0).contains(&t) { 1e6 } else { 9e6 }, None);
            print_run(&name, &r);
            for line in &r.trace {
                println!("    {line}");
            }
        }
        let name = "diag-outage-90s 3s";
        let r = run_full(name, 900.0, CAP, &|_| UNLIMITED, 50.0, 3.0, &|t| if (400.0..490.0).contains(&t) { 0.0 } else { 9e6 }, None);
        print_run(name, &r);
        for line in r.trace.iter().take(30) {
            println!("    {line}");
        }
        for seg in SEGMENTS {
            let name = format!("diag-steady-9M {seg}s");
            let r = run_full(&name, 900.0, CAP, &|_| UNLIMITED, 50.0, seg, &|_| 9e6, None);
            print_run(&name, &r);
            for line in r.trace.iter().take(400) {
                println!("    {line}");
            }
        }
        let trace = markov_link(40);
        let r = run_full("diag-markov-40 3s", 1200.0, CAP, &|_| UNLIMITED, 50.0, 3.0, &|t| trace[((t / 10.0) as usize).min(119)], None);
        print_run("diag-markov-40 3s", &r);
        for line in r.trace.iter().take(30) {
            println!("    {line}");
        }
        let trace = markov_link(190);
        let r = run_full("diag-markov-190 3s", 1200.0, CAP, &|_| UNLIMITED, 50.0, 3.0, &|t| trace[((t / 10.0) as usize).min(119)], None);
        print_run("diag-markov-190 3s", &r);
        for line in r.trace.iter().take(40) {
            println!("    {line}");
        }
    }
}
