//! dash.js's DYNAMIC strategy (BolaRule + ThroughputRule + InsufficientBufferRule, switched by the buffer), ported to the
//! server's request timing. The port note, with each rule's published formulas and constants and every server adaptation,
//! is scratchpad `dynamic-port.md`. It shares the measurement rules of the larafin controller (`asked`'s pairing, the paced
//! test, the lower bounds), so the two controllers differ only in the rate decision.

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

use crate::{Delivered, DECISION_STRIDE, MARGIN, MIN_INTERVAL, REAL_MAX_AGE, REAL_SECONDS, SAMPLE_MIN, SEEK, SEGMENT, decision_floor, index_under, rate, reserve as reserve_of};

/// dash.js `Settings.streaming.buffer.bufferTimeDefault`.
const BUFFER_TIME_DEFAULT: f64 = 18.0;
/// BolaRule: the minimum buffer, and its per-representation increment, seconds.
const MINIMUM_BUFFER_S: f64 = 10.0;
const MINIMUM_BUFFER_PER_LEVEL_S: f64 = 2.0;
/// `streaming.abr.hybridSwitchBufferTime`: DYNAMIC switches to BOLA at this buffer and back to the throughput rule under half.
pub(crate) const HYBRID_SWITCH_ON: f64 = 12.0;
pub(crate) const HYBRID_SWITCH_OFF: f64 = 6.0;
/// InsufficientBufferRule's `throughputSafetyFactor` and `segmentIgnoreCount`.
pub(crate) const INSUFFICIENT_SAFETY: f64 = 0.7;
pub(crate) const INSUFFICIENT_IGNORE: u32 = 2;
const SEGMENT_DEFAULT: f64 = SEGMENT;

/// The pairing record of the last delivery (as larafin's `asked`): index, bytes, request arrival, first body byte.
#[derive(Clone, Copy)]
struct Prev {
    index: i64,
    bytes: usize,
    arrived: Instant,
    body_at: Instant,
}

/// Per device state of the DYNAMIC strategy.
struct Dev {
    /// The rung held: the last decision's.
    rung: Option<i64>,
    /// The end of the furthest segment asked, and of the furthest delivered (the buffer counts what was served).
    requested: Option<f64>,
    served: Option<f64>,
    /// The last progress report: (wall time, position seconds, paused).
    position: Option<(Instant, f64, bool)>,
    /// The reserves seen at the decisions, for the paced test's target.
    reserves: VecDeque<(Instant, f64)>,
    /// BolaRule's state: STARTUP until the buffer holds a segment, STEADY after.
    bola_startup: bool,
    /// Whether BOLA is the active rule (DYNAMIC's hybrid switch), else the throughput rule.
    bola: bool,
    /// InsufficientBufferRule's ignore count: segments left before its cap applies (reset on a seek).
    ignore: u32,
    /// The duration of the segment asked last, seconds.
    segment: f64,
    prev: Option<Prev>,
    pending: Option<(i64, Instant)>,
    last_index: Option<i64>,
    retries: u32,
    /// The index whose body began to be delivered: a repeat of it is a stall; a repeat of an index whose body never started
    /// is the server being late, no stall signal.
    body_started: Option<i64>,
    /// The real (unpaced) samples over `REAL_SECONDS` of media: (bit/s, seconds).
    real: VecDeque<(f64, f64)>,
    last_real: Option<Instant>,
    /// The most recent paced sample, a lower bound on the link: (bit/s, its instant).
    lower: Option<(f64, Instant)>,
}

impl Dev {
    fn new() -> Self {
        Dev {
            rung: None,
            requested: None,
            served: None,
            position: None,
            reserves: VecDeque::new(),
            bola_startup: true,
            bola: false,
            ignore: INSUFFICIENT_IGNORE,
            segment: SEGMENT_DEFAULT,
            prev: None,
            pending: None,
            last_index: None,
            retries: 0,
            body_started: None,
            real: VecDeque::new(),
            last_real: None,
            lower: None,
        }
    }

    /// The seconds held past the position now (the buffer level BOLA and the other rules read).
    fn reserve(&self, now: Instant) -> Option<f64> {
        let (at, position, paused) = self.position?;
        let since = now.duration_since(at).as_secs_f64();
        Some(reserve_of(self.served.or(self.requested)?, position, since, paused))
    }

    /// The player's target, as larafin's: the largest reserve over 120 s, 50 s until one is seen.
    fn target(&mut self, now: Instant) -> f64 {
        while self.reserves.front().is_some_and(|(at, _)| now.duration_since(*at).as_secs_f64() > 120.0) {
            self.reserves.pop_front();
        }
        self.reserves.iter().map(|(_, r)| *r).reduce(f64::max).unwrap_or(50.0)
    }

    fn measured(&self) -> Option<f64> {
        (!self.real.is_empty()).then(|| self.real.iter().map(|(bps, _)| bps).sum::<f64>() / self.real.len() as f64)
    }

    fn fresh(&self, at: Option<Instant>, now: Instant) -> bool {
        at.is_some_and(|at| now.duration_since(at).as_secs_f64() <= REAL_MAX_AGE)
    }

    /// The throughput estimate, bit/s: the mean of the real samples (None when none is fresh). dash.js's
    /// `getSafeAverageThroughput`, with larafin's samples.
    fn estimate(&self, now: Instant) -> Option<f64> {
        if self.fresh(self.last_real, now) { self.measured() } else { None }
    }

    /// The support the BOLA up-switch guard reads: the larger of the estimate and the fresh paced lower bound. A lower bound
    /// supports the rate it reaches, never more.
    fn support(&self, now: Instant) -> Option<f64> {
        let lower = self.lower.filter(|(_, at)| self.fresh(Some(*at), now)).map(|(bps, _)| bps);
        match (self.estimate(now), lower) {
            (Some(e), Some(l)) => Some(e.max(l)),
            (e, l) => e.or(l),
        }
    }
}

/// BolaRule's utilities and parameters over `reps` (rung indices, ascending), then its choice at buffer `q` seconds:
/// the representation maximizing (Vp * (u_i - 1 + gp) - Q) / S_i. Returns the rung index chosen.
pub(crate) fn bola_choice(reps: &[i64], q: f64) -> i64 {
    if reps.len() < 2 {
        return reps[0];
    }
    let bitrates: Vec<f64> = reps.iter().map(|&k| rate(k) as f64).collect();
    let utilities: Vec<f64> = bitrates.iter().map(|b| b.ln() - bitrates[0].ln() + 1.0).collect();
    let buffer_time = BUFFER_TIME_DEFAULT.max(MINIMUM_BUFFER_S + MINIMUM_BUFFER_PER_LEVEL_S * reps.len() as f64);
    let u_max = utilities[utilities.len() - 1];
    let gp = (u_max - 1.0) / (buffer_time / MINIMUM_BUFFER_S - 1.0);
    let vp = MINIMUM_BUFFER_S / gp;
    let mut best = reps[0];
    let mut score = f64::NAN;
    for (i, &k) in reps.iter().enumerate() {
        let s = (vp * (utilities[i] - 1.0 + gp) - q) / bitrates[i];
        if score.is_nan() || s >= score {
            score = s;
            best = k;
        }
    }
    best
}

impl Dev {
    /// One decision at a segment's request: the rung for it, under the client's max `ceiling_bps`. `cap` is the cached
    /// measurement the stream starts from when no rung is held (margin-bounded, as larafin's start rung), else the floor.
    fn choose(&mut self, now: Instant, ceiling_bps: i64, cap: Option<i64>) -> i64 {
        let reserve = self.reserve(now);
        if let Some(r) = reserve {
            self.reserves.push_back((now, r));
        }
        let client = index_under(ceiling_bps).max(0);
        let grid = |k: i64| decision_floor(k.clamp(0, client), client, DECISION_STRIDE);
        let start = cap.map_or(0, |c| grid(index_under((c as f64 / MARGIN) as i64)));
        let current = grid(self.rung.unwrap_or(start));
        let r = reserve.unwrap_or(0.0);
        // The stall signal: a retry, or an empty buffer at the decision (BUFFER_EMPTY).
        let retried = std::mem::take(&mut self.retries) > 0;
        // DYNAMIC's hybrid switch, with its hysteresis (the buffer decides, as in dash.js's AbrController).
        self.bola = if self.bola { r >= HYBRID_SWITCH_OFF } else { r >= HYBRID_SWITCH_ON };
        let est = self.estimate(now);
        let throughput_rung = |bps: f64| grid(index_under((bps / MARGIN) as i64));
        // The primary rule: BOLA while the buffer is high, else the throughput rule. None is NO_CHANGE.
        let primary = if self.bola {
            if self.bola_startup {
                // BolaRule STARTUP: the throughput's rung; STEADY once the buffer holds a segment (after a pick).
                est.map(|e| {
                    let pick = throughput_rung(e);
                    if r >= self.segment {
                        self.bola_startup = false;
                    }
                    pick
                })
            } else {
                let bola = bola_choice(&(0..=client).filter(|k| k % DECISION_STRIDE == 0 || *k == client).collect::<Vec<_>>(), r);
                // BOLA-O guard: an up-move beyond what the throughput supports is held to it (never below the rung held).
                let support = self.support(now).map(throughput_rung).unwrap_or(0);
                Some(if bola > current && bola > support { support.max(current) } else { bola })
            }
        } else {
            est.map(throughput_rung)
        };
        // InsufficientBufferRule: lowest rung on an empty buffer or a retry; else 0.7 * throughput * buffer / segment,
        // after its ignore count.
        let insufficient = if self.ignore > 0 {
            None
        } else if retried || reserve.is_some_and(|x| x <= 0.0) {
            Some(0)
        } else {
            est.and_then(|e| {
                let bitrate = INSUFFICIENT_SAFETY * e * r / self.segment;
                (bitrate > 0.0).then(|| grid(index_under(bitrate as i64)))
            })
        };
        // The minimum over the rules that propose a change (dash.js's getMinSwitchRequest).
        let rung = match (primary, insufficient) {
            (Some(p), Some(i)) => p.min(i),
            (Some(p), None) => p,
            (None, Some(i)) => i,
            (None, None) => current,
        };
        let rung = grid(rung);
        self.rung = Some(rung);
        rung
    }
}

static DEVICES: LazyLock<Mutex<HashMap<String, Dev>>> = LazyLock::new(Default::default);

fn with<T>(device: &str, f: impl FnOnce(&mut Dev) -> T) -> T {
    let mut devices = DEVICES.lock().unwrap();
    f(devices.entry(device.to_owned()).or_insert_with(Dev::new))
}

pub fn start(device: &str) {
    DEVICES.lock().unwrap().insert(device.to_owned(), Dev::new());
}

pub fn report(device: &str, now: Instant, position: f64, paused: bool) {
    with(device, |d| d.position = Some((now, position, paused)));
}

/// The end of segment `start..end` asked: the furthest one held. A seek (more than `SEEK` from the furthest) restarts BOLA's
/// startup and the insufficient rule's ignore count, as dash.js's PLAYBACK_SEEKING does.
pub fn requested(device: &str, start: f64, end: f64) {
    with(device, |d| {
        d.requested = Some(match d.requested {
            Some(r) if (start - r).abs() <= SEEK => r.max(end),
            _ => {
                d.served = None;
                d.bola_startup = true;
                d.ignore = INSUFFICIENT_IGNORE;
                end
            }
        });
    });
}

/// Segment `index` (ending at `end` seconds) was delivered: the buffer counts it, the ignore count drops, and its pair
/// (the next request) may measure it.
pub fn delivered_to(device: &str, index: i64, end: f64, body_at: Instant, bytes: usize) {
    with(device, |d| {
        d.body_started = Some(index);
        d.served = Some(d.served.map_or(end, |s| s.max(end)));
        d.ignore = d.ignore.saturating_sub(1);
        if bytes < SAMPLE_MIN {
            return;
        }
        if let Some((asked, arrived)) = d.pending
            && asked == index
        {
            d.prev = Some(Prev { index, bytes, arrived, body_at });
        }
    });
}

/// Segment `index` of `seg` seconds is asked at `now`. Its sample is the previous delivery's, measured as larafin's `asked`
/// does: bytes over the receive time. A paced request gives a lower bound, kept as `lower`. Returns the real sample.
pub fn asked(device: &str, now: Instant, index: i64, seg: f64) -> Option<Delivered> {
    with(device, |d| {
        if d.last_index == Some(index) {
            // A stall signal only when the link failed to carry the body (see `Dev::body_started`).
            if d.body_started == Some(index) {
                d.retries += 1;
            }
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
        let interval = now.saturating_duration_since(p.arrived).as_secs_f64();
        let receive = now.saturating_duration_since(p.body_at).as_secs_f64();
        if receive < MIN_INTERVAL {
            return None;
        }
        let bps = p.bytes as f64 * 8.0 / receive;
        // Paced, as larafin's test: the buffer near the target, or the requests a segment apart while the reserve holds.
        let near_target = reserve.is_some_and(|r| r >= (target - 2.0 * prev_seg).max(2.0 * 12.0));
        let steady = interval >= 0.95 * prev_seg && reserve.is_some_and(|r| previous_reserve.is_some_and(|q| r >= q - 0.5));
        if near_target || steady {
            d.lower = Some((bps, now));
            return None;
        }
        push(&mut d.real, bps, prev_seg);
        d.last_real = Some(now);
        Some(Delivered { bps, persist: false })
    })
}

fn push(window: &mut VecDeque<(f64, f64)>, bps: f64, seconds: f64) {
    window.push_back((bps, seconds));
    let mut media: f64 = window.iter().map(|(_, s)| s).sum();
    while media - window.front().map_or(0.0, |(_, s)| *s) >= REAL_SECONDS {
        let (_, s) = window.pop_front().unwrap_or_default();
        media -= s;
    }
}

/// Decides the rung for the segment asked (`cap` as in `Dev::choose`); the switch cost is not modelled by dash.js and is
/// ignored here.
pub fn decide(device: &str, now: Instant, ceiling_bps: i64, cap: Option<i64>) {
    with(device, |d| {
        d.choose(now, ceiling_bps, cap);
    });
}

pub fn limit(device: &str) -> Option<i64> {
    DEVICES.lock().unwrap().get(device)?.rung.map(rate)
}

pub fn end(device: &str) -> bool {
    DEVICES.lock().unwrap().remove(device).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bola_picks_the_lowest_rung_on_an_empty_buffer_and_climbs_with_it() {
        let reps: Vec<i64> = (0..=60).filter(|k| k % 5 == 0 || *k == 60).collect();
        assert_eq!(bola_choice(&reps, 0.0), reps[0]);
        assert!(bola_choice(&reps, 60.0) > bola_choice(&reps, 5.0));
    }

    #[test]
    fn the_hybrid_switch_has_hysteresis_between_six_and_twelve_seconds() {
        let mut d = Dev::new();
        let t0 = Instant::now();
        d.position = Some((t0, 0.0, false));
        d.requested = Some(8.0);
        d.choose(t0, 100_000_000, Some(3_000_000));
        assert!(!d.bola, "8 s held: below the on-threshold");
        d.requested = Some(14.0);
        d.choose(t0, 100_000_000, Some(3_000_000));
        assert!(d.bola, "14 s held: BOLA on");
        d.requested = Some(8.0);
        d.choose(t0, 100_000_000, Some(3_000_000));
        assert!(d.bola, "8 s held: still on (off is under 6 s)");
    }
}
