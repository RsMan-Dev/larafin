//! `Hybrid`: dash.js's DYNAMIC rules on larafin's measurement, at a continuous rate (bit/s), not on a grid of rungs.
//!
//! - With a fresh real estimate (`Device::measured_recent`, the bytes-weighted mean of the real samples): the throughput rule is `real / MARGIN`,
//!   BOLA is its continuous closed form (`bola_bps`) with dash.js's up-switch guard on the estimate, and the insufficient-buffer
//!   rule is `0.7 · real · buffer / segment`. The rules switch at 12 s / 6 s of buffer (DYNAMIC's hysteresis).
//! - Without one (`blind`): the server sees only the timing of its requests. A full buffer makes them paced, so a measure is then
//!   only a lower bound and can never prove a margin. The rate is BOLA on the buffer alone (Huang et al., SIGCOMM 2014), with
//!   every up-step bounded and verified by the buffer two segments later (`Up`, `blind_top`).
//! - A change is made only past a share of the rate held (`SWITCH_MIN`, `COPY_SWITCH_MIN`), a stall drop excepted. An up-switch
//!   pays its delivery cost, as in the previous version.
//!
//! The client's max is never exceeded. The rate is exposed as a fine rung's rate (`limit`), at most the rate decided. The design,
//! and the derivations of each constant, is scratchpad `hybrid-design.md` (sections 1-11).

use std::collections::{HashMap, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::Instant;

use crate::dynamic::{HYBRID_SWITCH_OFF, HYBRID_SWITCH_ON, INSUFFICIENT_IGNORE, INSUFFICIENT_SAFETY};
use crate::{index_under, rate, Decider, Delivered, Device, ABSORBED, DECISION_STRIDE, DEVICES, HOLD_UP, MARGIN, SAMPLE_MIN, SEEK, STEP};

/// A change is made only when it moves the rate by more than this share of the rate held (anti-oscillation, design 11.4).
const SWITCH_MIN: f64 = 0.10;
/// The same, for a copy: a switch that restarts the delivery needs a stronger hysteresis (design 11.4).
const COPY_SWITCH_MIN: f64 = 0.25;
/// Blind mode: the largest up-step per decision, as a factor (design 11.3).
const BLIND_STEP: f64 = 1.15;
/// The largest up-step per decision, as a factor of the rate held, on a measured estimate: one burst sample must not jump the
/// stream several rungs. Decreases are not limited. dash.js guards its up-switches with the smaller of the fast and slow
/// throughput EWMAs; this is the bound on a single decision instead.
const MAX_UP: f64 = 2.0;
/// The buffer is falling when it has dropped by more than this, seconds, since the last decision. Only a falling buffer bounds
/// the rate by the throughput (the insufficient-buffer rule): a filling buffer says nothing about the link now, and the rule
/// would take a fresh estimate for a drop it did not cause (a restart's first segments fill the buffer from near empty).
const FALLING_S: f64 = 0.25;
/// Blind mode: an up-step stands only if the buffer has not fallen this many segments after it (design 11.3).
const BLIND_CHECK_SEGMENTS: u32 = 2;
/// Blind mode: the buffer may fall by this many seconds without undoing an up-step (sampling jitter of the reserve). A fall
/// beyond it is the signal: a step that drains the buffer is undone, whatever the segment's duration.
const BLIND_DROP_S: f64 = 0.25;
/// Blind probing (a full buffer, no fresh real sample): the time between two changes, seconds; the first step, the least
/// step (the search never stops: the link may change), and the largest one, as shares of the rate held.
const PROBE_WAIT_S: f64 = 10.0;
const PROBE_STEP_FIRST: f64 = 0.30;
const PROBE_STEP_MIN: f64 = 0.03;
const PROBE_STEP_MAX: f64 = 0.50;
/// A probe stands if, `PROBE_VERIFY` decisions after the one following its switch (the switch's own dip is past then), the
/// buffer has not fallen by more than `PROBE_FALL_S`; a rate held whose buffer falls `DRAIN_S` under its recent peak is
/// over the link, and steps down.
const PROBE_VERIFY: u32 = 2;
const PROBE_FALL_S: f64 = 0.5;
const DRAIN_S: f64 = 1.0;
/// The recent reserves the peak and the drain are read against, seconds of decisions: long enough for a slow drift to show.
const PEAK_WINDOW_S: f64 = 60.0;
/// A link under the rate held is acted on while the buffer is this far under its recent peak, down to the link at once;
/// under `REACT_LOW_S` the rate goes to the throughput rule (the link over the margin) instead.
const REACT_DROP_S: f64 = 5.0;
const REACT_LOW_S: f64 = 25.0;
/// A real sample older than this, seconds, is no reading of the link while the buffer is full (the player is paced).
pub(crate) const REAL_BLIND_S: f64 = 10.0;

/// BOLA's minimum buffer, seconds (dash.js `MINIMUM_BUFFER_S`), its default buffer time (`BUFFER_TIME_DEFAULT`), and the time
/// added per level (`MINIMUM_BUFFER_PER_LEVEL_S`).
const BOLA_MIN_BUFFER_S: f64 = 10.0;
const BOLA_BUFFER_TIME_S: f64 = 18.0;
const BOLA_PER_LEVEL_S: f64 = 2.0;

/// BOLA's parameters `(Vp, gp)` over the ladder from `floor` to `top` (bit/s), of `levels` decision rungs: dash.js's
/// `_calculateBolaParameters`, with the utilities `u = ln(S / floor) + 1`. Requires `top > floor`.
fn bola_params(floor: f64, top: f64, levels: usize) -> (f64, f64) {
    let u_max = (top / floor).ln() + 1.0;
    let buffer_time = BOLA_BUFFER_TIME_S.max(BOLA_MIN_BUFFER_S + BOLA_PER_LEVEL_S * levels as f64);
    let gp = (u_max - 1.0) / (buffer_time / BOLA_MIN_BUFFER_S - 1.0);
    (BOLA_MIN_BUFFER_S / gp, gp)
}

/// BOLA's continuous choice at a buffer of `q` seconds, in [floor, top] (bit/s). It maximizes
/// `f(S) = (Vp · (ln(S / floor) + gp) − q) / S`. Setting `f'(S) = 0` gives `ln(S / floor) = 1 − gp + q / Vp`, a single maximum
/// (design 11.2): `S* = floor · exp(1 − gp + q / Vp)`, clamped.
pub(crate) fn bola_bps(q: f64, floor: f64, top: f64, levels: usize) -> f64 {
    if top <= floor {
        return floor;
    }
    let (vp, gp) = bola_params(floor, top, levels);
    (floor * (1.0 - gp + q / vp).exp()).clamp(floor, top)
}

/// The smallest rate whose segment of `seg` seconds is measurable (at least `SAMPLE_MIN` bytes), at least the floor, at most
/// `client`. A stall drops to it: a segment below it is no sample, so a stream there could not climb back (design 10.3).
fn measurable_bps(seg: f64, floor: f64, client: f64) -> f64 {
    (SAMPLE_MIN as f64 * 8.0 / seg).max(floor).min(client)
}

/// The decision rungs up to `client`, and `client` itself: the ladder BOLA's parameters count the levels of.
fn ladder(client: i64) -> Vec<i64> {
    (0..=client).filter(|k| k % DECISION_STRIDE == 0 || *k == client).collect()
}

/// The inputs of one decision: the measurement (read under the lock in `Hybrid::decide`) and the request's own values.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Inputs {
    /// The seconds held past the position; None before the first progress report.
    pub reserve: Option<f64>,
    /// The mean of the fresh real samples, bit/s; None when none is fresh (blind mode).
    pub real: Option<f64>,
    /// The goodput of the last fresh deliveries, bit/s, latency included (`Device::goodput`); None when too few.
    pub goodput: Option<f64>,
    /// The duration of the segment asked, seconds.
    pub segment: f64,
    /// The delivery cost of a switch, seconds: 0 in place, the restart's delay for a copy.
    pub switch_s: f64,
    /// Whether the segment asked is a retry of the last one: a stall signal.
    pub retried: bool,
    /// The player's max, bit/s: a rung of the fine ladder, never above the ceiling.
    pub client: f64,
    /// The rate a stream starts from when none is held, bit/s: the cached measurement's over the margin, else the floor.
    pub start: f64,
    /// The real samples taken so far on the device (`Device::real_samples`): a count that only grows.
    pub samples: u64,
}

/// An up-step not yet verified by the buffer (blind mode, design 11.3): the rate before it, the reserve at it, and the
/// decisions since.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Up {
    pub from: f64,
    pub reserve: f64,
    pub segments: u32,
}

/// The rule state of one stream, carried across its decisions.
#[derive(Clone, Debug)]
pub(crate) struct State {
    /// The rate held, bit/s: the last decision's.
    pub rate: Option<f64>,
    /// The last decision's up-move was cut by `MAX_UP`: the climb it began goes on, its next step is no new move to judge.
    pub capped: bool,
    /// DYNAMIC's active rule: BOLA when true, the throughput rule when false.
    pub bola: bool,
    /// BOLA's startup: until a segment is buffered, the rate follows the throughput.
    pub bola_startup: bool,
    /// The insufficient-buffer rule's ignore count: segments left before it applies (reset on a seek).
    pub ignore: u32,
    /// Up-steps taken blind and not yet verified, oldest first.
    pub ups: VecDeque<Up>,
    /// The rate the buffer last showed to be too high for the blind climb: no blind up-step above it until a real sample comes.
    pub blind_top: Option<f64>,
    /// Blind probing: the step, the probe running, the decisions since the last change, the recent reserves.
    pub step: f64,
    pub probe: Option<Probe>,
    pub since_change: u32,
    pub reserves: VecDeque<f64>,
    /// The direction of the last blind change: 1 up, -1 down, 0 none. The step widens while the direction holds and
    /// narrows when it turns.
    pub last_dir: i8,
    /// The sample count when the last up-move was decided. A real-estimate up-move waits until a sample taken after it has
    /// arrived: a burst link reveals its sustained rate only on segments large enough to outlast the burst, so each step up
    /// must be measured before the next one (the segment encoded at the new rate). Down-moves are never held.
    pub up_at: Option<u64>,
    /// The reserve at the last decision, to tell a falling buffer from a filling one (`FALLING_S`).
    pub last_reserve: Option<f64>,
}

/// A blind probe: the rate before it, the reserve after the switch's dip (the decision after it), and the decisions since.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Probe {
    pub from: f64,
    pub base: Option<f64>,
    pub decisions: u32,
}

impl State {
    pub fn new() -> Self {
        State {
            rate: None,
            capped: false,
            bola: false,
            bola_startup: true,
            ignore: INSUFFICIENT_IGNORE,
            ups: VecDeque::new(),
            blind_top: None,
            step: PROBE_STEP_FIRST,
            probe: None,
            since_change: 0,
            reserves: VecDeque::new(),
            last_dir: 0,
            up_at: None,
            last_reserve: None,
        }
    }

    /// A seek: BOLA starts again, and the insufficient rule's ignore count (as dash.js's PLAYBACK_SEEKING). Pending up-steps
    /// are no longer about the buffer they were taken on.
    pub fn restart(&mut self) {
        self.bola_startup = true;
        self.ignore = INSUFFICIENT_IGNORE;
        self.ups.clear();
        self.probe = None;
        self.reserves.clear();
    }
}

/// The link's rate now, bit/s: the one definition of it. While the buffer sits under its recent peak (`dipped`), the lower of
/// the real estimate and the goodput, which keeps the latency a small segment pays; otherwise the real estimate.
fn link_bps(i: &Inputs, dipped: bool) -> Option<f64> {
    let real = i.real?;
    Some(match i.goodput {
        Some(goodput) if dipped => real.min(goodput),
        _ => real,
    })
}

/// The reaction to a link under the rate held: while the buffer is `REACT_DROP_S` under its recent peak, the rate goes down at
/// once to the link, and under `REACT_LOW_S` to the link over the margin. Not made for a change under `SWITCH_MIN`.
fn react_drop(r: f64, peak: f64, link: Option<f64>, current: f64) -> Option<f64> {
    let e = link?;
    if peak - r < REACT_DROP_S {
        return None;
    }
    let to = if r < REACT_LOW_S { e / MARGIN } else { e };
    (to < current * (1.0 - SWITCH_MIN)).then_some(to)
}

/// Pushes the reserve of a decision into the recent window (`PEAK_WINDOW_S` of decisions).
fn push_reserve(s: &mut State, r: f64, seg: f64) {
    s.reserves.push_back(r);
    while s.reserves.len() > (PEAK_WINDOW_S / seg).ceil() as usize {
        s.reserves.pop_front();
    }
}

/// The rate for the segment asked, bit/s, from the inputs: the rules in the order below. Pure. The result is in [floor, client].
pub(crate) fn decide_bps(s: &mut State, i: &Inputs) -> f64 {
    let floor = rate(0) as f64;
    let client = i.client.max(floor);
    let r = i.reserve.unwrap_or(0.0);
    let seg = i.segment;
    let current = s.rate.unwrap_or(i.start).clamp(floor, client);
    // The buffer fell since the last decision (`FALLING_S`); an empty buffer is a stall only once it held something.
    let falling = i.reserve.is_some_and(|x| s.last_reserve.is_some_and(|q| x < q - FALLING_S));
    let ran_out = i.reserve.is_some_and(|x| x <= 0.0) && s.last_reserve.is_some_and(|q| q > 0.0);
    s.last_reserve = i.reserve;
    // The stream's first segment, before any report or sample: the start (cached link, stall cap, else the client's ask),
    // not the empty buffer's floor; the next segments measure the link.
    if s.rate.is_none() && i.reserve.is_none() && i.real.is_none() {
        s.rate = Some(current);
        return current;
    }
    let levels = ladder(index_under(client as i64)).len();

    // DYNAMIC's switch between the rules, with its hysteresis: the buffer decides.
    s.bola = if s.bola { r >= HYBRID_SWITCH_OFF } else { r >= HYBRID_SWITCH_ON };
    push_reserve(s, r, seg);
    let peak = s.reserves.iter().copied().fold(0.0, f64::max);
    let link = link_bps(i, peak - r > FALLING_S);

    // 1. Blind up-steps are verified by the buffer `BLIND_CHECK_SEGMENTS` decisions later. A fall of the buffer undoes the
    // earliest failing step, to the rate before it, and no blind up-step goes above that rate until a real sample returns.
    if i.real.is_some() {
        s.ups.clear();
        s.blind_top = None;
    }
    for up in s.ups.iter_mut() {
        up.segments += 1;
    }
    let mut undone: Option<f64> = None;
    while let Some(up) = s.ups.front().copied() {
        if up.segments < BLIND_CHECK_SEGMENTS {
            break;
        }
        s.ups.pop_front();
        if r < up.reserve - BLIND_DROP_S {
            undone = Some(undone.map_or(up.from, |f: f64| f.min(up.from)));
        }
    }
    if let Some(from) = undone {
        s.ups.clear();
        s.blind_top = Some(from);
        let to = current.min(from);
        s.rate = Some(to);
        return to;
    }

    // 2. The rules that propose a rate. BOLA on the buffer; the throughput rule is the link over the margin; BOLA never goes
    // under the throughput rule with a link (its falling branch is held to it).
    let bola = bola_bps(r, floor, client, levels);
    let throughput = link.map(|e| e / MARGIN);
    let primary = match throughput {
        Some(t) if s.bola => {
            if s.bola_startup {
                if r >= seg {
                    s.bola_startup = false;
                }
                t
            } else if bola > current && bola > t {
                // The BOLA-O guard, on the real estimate only: an up-move past the throughput's rate is held to it.
                t.max(current)
            } else if bola < current {
                // dash.js's placeholder buffer: BOLA takes over at the rate held, down to the throughput's and no lower.
                bola.max(t).min(current)
            } else {
                bola
            }
        }
        Some(t) => t,
        // No estimate under a short buffer, at the start or under it: the rate the stream started at (the cached link, the
        // stall cap) is held. BOLA's floor at a filling buffer is no measurement, so it is not taken for one. A rate climbed
        // past the start blindly falls with BOLA, and the insufficient rule below still drops on a retry or an empty buffer.
        None if !s.bola && current <= i.start => current,
        None => bola,
    };
    // The insufficient-buffer rule: a retry, or an empty buffer, drops to the measurable rate (a floor segment is no sample),
    // and a falling buffer is bounded by 0.7 · link · buffer / segment. The ignore count comes first.
    let insufficient = if s.ignore > 0 {
        None
    } else if i.retried || ran_out {
        Some(current.min(measurable_bps(seg, floor, client)))
    } else if !falling {
        // A filling buffer is not bounded by the link.
        None
    } else {
        link.and_then(|e| {
            let bps = INSUFFICIENT_SAFETY * e * r / seg;
            (bps > 0.0).then_some(bps)
        })
    };
    // 3. The reaction to a link under the rate held, and the minimum over the rules that propose a change (dash.js's
    // getMinSwitchRequest). A stall or a reaction is made at once: the hysteresis must not hold it back.
    let react = react_drop(r, peak, link, current);
    let proposed = [insufficient, react].into_iter().flatten().fold(primary, f64::min).clamp(floor, client);
    let stall = [insufficient, react].into_iter().flatten().any(|q| q < current);

    // 4. Blind (a full buffer, no fresh real sample): the rate searches the link by steps that halve on each failure and widen
    // while they stand, a step every `PROBE_WAIT_S`; it never stops, the link may change. A stall is decided above.
    if i.real.is_none() && !stall && r >= HYBRID_SWITCH_ON {
        let to = blind(s, r, seg, current, proposed.max(current).min(client), falling).clamp(floor, client);
        s.rate = Some(to);
        return to;
    }
    s.probe = None;
    let mut to = proposed;
    // What the rules want, before the cap below: the hysteresis judges the move by it, the cap only paces it.
    let wanted = to;
    // 5. Up-moves: at most `MAX_UP` times the rate held in one decision, a blind one at most one step, and held by the
    // hysteresis and the delivery cost of a switch up.
    let climbing = std::mem::take(&mut s.capped);
    if to > current * MAX_UP {
        to = current * MAX_UP;
        s.capped = true;
    }
    if i.real.is_none() && to > current {
        // Blind: at most one step up per decision, and never above the blind top while it stands. A blind step is never under
        // the anti-oscillation threshold, or it would never be taken.
        let share = if i.switch_s >= crate::COPY_RESTART_S { COPY_SWITCH_MIN } else { SWITCH_MIN };
        to = to.min(current * BLIND_STEP.max(1.0 + share + 0.01));
        if let Some(top) = s.blind_top {
            to = to.min(top.max(current));
        }
    }
    // Anti-oscillation: a change smaller than the share of the rate held is not made, unless it is a stall.
    // The copy's threshold for a copy's restart only: an in-place switch (`RESTART_S`) is no copy.
    let min_share = if i.switch_s >= crate::COPY_RESTART_S { COPY_SWITCH_MIN } else { SWITCH_MIN };
    if !stall && (to - current).abs() <= min_share * current {
        to = current;
    }
    // A switch up pays its delivery cost: the buffer covers the restart and a segment, and the move is big enough (or the
    // buffer absorbs the cost many times over). A switch down is never held: it is decided before the buffer runs out.
    if to > current {
        let cost = i.switch_s + seg;
        let covered = r >= cost;
        let far = climbing || wanted / current >= STEP.powi((HOLD_UP * DECISION_STRIDE) as i32);
        let absorbed = r >= ABSORBED * cost;
        if !(covered && (far || absorbed)) {
            to = current;
        }
    }
    // A measured up-move waits for a sample taken after the last one: the segment encoded at the rate it stepped to. Until
    // then the rate held stands (the buffer's and the throughput's downward moves are not held).
    if i.real.is_some() && to > current && s.up_at.is_some_and(|n| i.samples <= n) {
        to = current;
    }
    if i.real.is_none() && to > current {
        s.ups.push_back(Up { from: current, reserve: r, segments: 0 });
    }
    if to > current {
        s.up_at = Some(i.samples);
    }
    // A climb held back (or reversed) is over: the next up-move is judged afresh.
    if to <= current {
        s.capped = false;
    }
    s.rate = Some(to);
    to
}

/// The device's last paced sample, a lower bound on its link, bit/s (for the logs).
fn d_lower(device: &str) -> Option<i64> {
    DEVICES.lock().unwrap().get(device)?.lower.map(|(bps, _)| bps as i64)
}

/// The blind search's decision: the rate for the segment asked, from the reserve `r` (already in the window), the rate held,
/// BOLA's `top` and whether the buffer is `falling`. A probe is not taken while it falls.
fn blind(s: &mut State, r: f64, seg: f64, current: f64, top: f64, falling: bool) -> f64 {
    let wait = (PROBE_WAIT_S / seg).ceil() as u32;
    s.since_change += 1;
    let peak = s.reserves.iter().copied().fold(0.0, f64::max);
    if let Some(mut p) = s.probe {
        p.decisions += 1;
        let Some(base) = p.base else {
            p.base = Some(r);
            s.probe = Some(p);
            return current;
        };
        if p.decisions <= PROBE_VERIFY {
            s.probe = Some(p);
            return current;
        }
        s.probe = None;
        if r < base - PROBE_FALL_S {
            s.since_change = 0;
            // Over the link: back to the rate before the probe, which stood; the direction turned, so a finer step.
            turn(s, -1);
            return p.from;
        }
        // It stands: the next probe waits from this one's start (`since_change` kept).
        turn(s, 1);
        return current;
    }
    if s.since_change < wait {
        return current;
    }
    if r < peak - DRAIN_S {
        // The rate held drains the buffer: a step down (wider if the last change was down too: the link is falling).
        s.since_change = 0;
        turn(s, -1);
        return current / (1.0 + s.step);
    }
    // A probe only from a buffer back at its recent top and not falling: a buffer still refilling says nothing of a higher rate.
    if top > current && r >= peak - PROBE_FALL_S && !falling {
        s.since_change = 0;
        s.probe = Some(Probe { from: current, base: None, decisions: 0 });
        return (current * (1.0 + s.step)).min(top);
    }
    current
}

/// A blind change in direction `dir`: the step widens while the direction holds, narrows when it turns.
fn turn(s: &mut State, dir: i8) {
    s.step = if s.last_dir == dir { (s.step * 1.5).min(PROBE_STEP_MAX) } else { (s.step / 2.0).max(PROBE_STEP_MIN) };
    s.last_dir = dir;
}

/// One stream's state: the rules' state, and the end of the furthest segment asked (for a seek's detection).
struct Stream {
    state: State,
    requested: Option<f64>,
}

static STREAMS: LazyLock<Mutex<HashMap<String, Stream>>> = LazyLock::new(Default::default);

fn with_stream<T>(device: &str, f: impl FnOnce(&mut Stream) -> T) -> T {
    let mut streams = STREAMS.lock().unwrap();
    f(streams.entry(device.to_owned()).or_insert_with(|| Stream { state: State::new(), requested: None }))
}

/// The DYNAMIC strategy on larafin's measurement, at a continuous rate (`controller()` with `ABR_CONTROLLER=hybrid`).

pub struct Hybrid;

impl Decider for Hybrid {
    fn start(&self, device: &str) {
        crate::start(device);
        STREAMS.lock().unwrap().insert(device.to_owned(), Stream { state: State::new(), requested: None });
    }

    fn report(&self, device: &str, now: Instant, position: f64, paused: bool) {
        crate::report(device, now, position, paused)
    }

    fn requested(&self, device: &str, start: f64, end: f64) {
        with_stream(device, |s| {
            let seek = !s.requested.is_some_and(|r| (start - r).abs() <= SEEK);
            s.requested = Some(match s.requested {
                Some(r) if !seek => r.max(end),
                _ => end,
            });
            if seek {
                s.state.restart();
            }
        });
        crate::requested(device, start, end)
    }

    fn delivered_to(&self, device: &str, index: i64, end: f64, body_at: Instant, bytes: usize) {
        with_stream(device, |s| s.state.ignore = s.state.ignore.saturating_sub(1));
        crate::delivered_to(device, index, end, body_at, bytes)
    }

    fn asked(&self, device: &str, now: Instant, index: i64, seg: f64) -> Option<Delivered> {
        crate::asked(device, now, index, seg)
    }

    fn decide(&self, device: &str, now: Instant, ceiling_bps: i64, cap: Option<i64>, switch_s: f64) {
        let floor = rate(0) as f64;
        // The player's max: the fine rung at or under the ceiling, so the rate decided never passes the ceiling.
        let client = rate(index_under(ceiling_bps.max(0))) as f64;
        let inputs = {
            let mut devices = DEVICES.lock().unwrap();
            let d = devices.entry(device.to_owned()).or_insert_with(Device::new);
            let reserve = d.reserve(now);
            // Each real sample counts by its own age: a sample older than `REAL_MAX_AGE` is no estimate of the link now.
            // With the buffer full the player is paced: a real sample older than `REAL_BLIND_S` no longer reads the link,
            // and the blind search takes over (it is kept under a low buffer, where the throughput rule needs it).
            let fresh = d.last_real.is_some_and(|at| now.duration_since(at).as_secs_f64() <= REAL_BLIND_S);
            let real = d.measured_recent(now).filter(|_| fresh || reserve.is_some_and(|r| r < HYBRID_SWITCH_ON));
            let retried = std::mem::take(&mut d.retries) > 0;
            // The start: the persisted average over the margin, else the stall cap (already what came through, less the
            // margin), else the client's own ask, as Jellyfin starts it: the segments that follow measure the link.
            let start = d.seed.map(|bps| bps / MARGIN).or(cap.map(|c| c as f64)).unwrap_or(client).clamp(floor, client);
            let goodput = d.goodput(now);
            Inputs { reserve, real, goodput, segment: d.segment, switch_s, retried, client, start, samples: d.real_samples }
        };
        with_stream(device, |s| {
            let to = decide_bps(&mut s.state, &inputs);
            // Each decision's inputs, for the logs: what the rules saw.
            tracing::info!(
                device,
                reserve = ?inputs.reserve.map(|r| (r * 10.0).round() / 10.0),
                real = ?inputs.real.map(|e| e as i64),
                lower = ?d_lower(device),
                bola = s.state.bola,
                blind_top = ?s.state.blind_top.map(|b| b as i64),
                to = to as i64,
                "adaptive bitrate: decision"
            );
        });
    }

    /// The rate decided, as the fine rung at or under it. At the client's max too: the max is a rate the stream is held to, not
    /// "no cap" (a None there would return the stream to the URL's rate).
    fn limit(&self, device: &str) -> Option<i64> {
        let streams = STREAMS.lock().unwrap();
        let state = &streams.get(device)?.state;
        state.rate.map(|bps| rate(index_under(bps as i64)))
    }

    fn end(&self, device: &str) -> bool {
        STREAMS.lock().unwrap().remove(device);
        crate::end(device)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MBIT: f64 = 1e6;

    fn floor() -> f64 {
        rate(0) as f64
    }

    /// Inputs at a 3 s segment: a buffer of `r` seconds, the player's max `client_bps`, a start.
    fn inputs(r: f64, real: Option<f64>, client_bps: f64, start: f64) -> Inputs {
        Inputs {
            reserve: Some(r),
            real,
            goodput: None,
            segment: 3.0,
            switch_s: 0.0,
            retried: false,
            client: rate(index_under(client_bps as i64)) as f64,
            start,
            samples: 0,
        }
    }

    fn held(bps: f64) -> State {
        State { rate: Some(bps), bola_startup: false, ..State::new() }
    }

    #[test]
    fn at_the_max_the_limit_is_the_clients_top_rung() {
        // Nothing measured and no start: the stream starts at the client's max, which is its own top rung. The limit is that
        // rung, not None: None would hand the stream back to the URL's rate.
        let device = "test-device-limit-at-max";
        Hybrid.start(device);
        Hybrid.decide(device, Instant::now(), 3_000_000, None, 0.0);
        let top = rate(index_under(3_000_000));
        assert_eq!(Hybrid.limit(device), Some(top), "the limit at the max is the client's top rung");
        Hybrid.end(device);
    }

    #[test]
    fn the_player_max_is_never_exceeded() {
        // A real estimate far above the max, a long buffer, a start from a huge cache: the rate stays at or under the max.
        let client = rate(index_under((3.0 * MBIT) as i64)) as f64;
        let mut s = State::new();
        for _ in 0..40 {
            let to = decide_bps(&mut s, &inputs(80.0, Some(500.0 * MBIT), 3.0 * MBIT, 150.0 * MBIT));
            assert!(to <= client, "rate {to} over the player's max {client}");
        }
    }

    #[test]
    fn the_blind_climb_is_one_step_per_probe_wait() {
        // Nothing real, a full buffer that holds: a step at most every PROBE_WAIT_S, each at most PROBE_STEP_MAX.
        let mut s = held(1.0 * MBIT);
        let mut last = 1.0 * MBIT;
        let mut changes = 0;
        for _ in 0..80 {
            let to = decide_bps(&mut s, &inputs(60.0, None, 100.0 * MBIT, floor()));
            assert!(to >= last, "the climb is monotone while the buffer holds: {to} < {last}");
            assert!(to <= last * (1.0 + PROBE_STEP_MAX) * (1.0 + 1e-9), "one bounded step: {last} -> {to}");
            if to > last {
                changes += 1;
            }
            last = to;
        }
        // 80 decisions of 3 s: at most one change per PROBE_WAIT_S.
        assert!(changes as f64 <= 80.0 * 3.0 / PROBE_WAIT_S + 1.0, "{changes} changes");
        assert!(last >= 4.0 * MBIT, "a full buffer climbs blind: {last}");
    }

    /// The blind search on a link of `link` bit/s: the reserve follows the rate (capped at 50 s), `n` decisions of 3 s.
    fn search(s: &mut State, link: impl Fn(usize) -> f64, n: usize, r: &mut f64) -> Vec<f64> {
        let mut rates = Vec::new();
        for k in 0..n {
            let to = decide_bps(s, &inputs(*r, None, 100.0 * MBIT, floor()));
            *r = (*r + 3.0 * (link(k) / to - 1.0)).min(50.0);
            if std::env::var("HYB_TRACE").is_ok() {
                eprintln!("T {k} to={:.2} r={:.1} step={:.3} probe={}", to / 1e6, r, s.step, s.probe.is_some());
            }
            rates.push(to);
        }
        rates
    }

    #[test]
    fn the_blind_search_settles_near_the_link_and_keeps_probing() {
        // 4 Mbit/s, from 2.8: the rate settles within a few percent under it, never drains the buffer, and still probes.
        let mut s = held(2.8 * MBIT);
        let mut r = 50.0;
        let rates = search(&mut s, |_| 4.0 * MBIT, 300, &mut r);
        let tail = &rates[200..];
        let mean = tail.iter().sum::<f64>() / tail.len() as f64;
        assert!(mean > 3.4 * MBIT && mean < 4.2 * MBIT, "settles near the link: {mean}");
        assert!(r > 30.0, "the buffer holds: {r}");
        assert!(tail.windows(2).any(|w| w[1] > w[0]), "it keeps probing");
    }

    #[test]
    fn the_blind_search_follows_a_link_that_rises() {
        // The TV turned off: 3.5 Mbit/s for 5 min, then 8 Mbit/s. The rate climbs past 6 Mbit/s within 3 minutes of it.
        let mut s = held(2.8 * MBIT);
        let mut r = 50.0;
        let rates = search(&mut s, |k| if k < 100 { 3.5 * MBIT } else { 8.0 * MBIT }, 160, &mut r);
        assert!(rates[159] > 6.0 * MBIT, "follows the link up: {}", rates[159]);
        assert!(r > 30.0, "the buffer holds: {r}");
    }

    #[test]
    fn a_real_sample_lifts_the_blind_cap() {
        let mut s = State { blind_top: Some(5.0 * MBIT), ..held(5.0 * MBIT) };
        decide_bps(&mut s, &inputs(60.0, Some(40.0 * MBIT), 100.0 * MBIT, 0.0));
        assert!(s.blind_top.is_none(), "a fresh real sample clears the blind cap");
    }

    #[test]
    fn the_blind_rule_drops_at_once_when_the_buffer_falls() {
        // A held high rate on an empty buffer: BOLA drops, and the drop is not held by the hysteresis.
        let mut s = held(20.0 * MBIT);
        let to = decide_bps(&mut s, &inputs(2.0, None, 100.0 * MBIT, 0.0));
        assert!(to < 20.0 * MBIT, "the rate falls with the buffer: {to}");
    }

    #[test]
    fn bola_taking_over_on_a_rising_buffer_stays_at_the_throughput_rate() {
        // Seen live: 5.6 Mbit/s held, a 14.7 s buffer rising, a real 7.0 Mbit/s estimate: BOLA read 2.15 Mbit/s. The rate
        // comes down to the throughput's (7.0 / 1.3), not to BOLA's low rung.
        let mut s = State { bola: true, last_reserve: Some(12.5), ..held(5.6 * MBIT) };
        let to = decide_bps(&mut s, &inputs(14.7, Some(7.0 * MBIT), 100.0 * MBIT, 0.0));
        assert!(to >= 7.0 * MBIT / MARGIN * (1.0 - 1e-9), "held at the throughput rate at least: {to}");
        assert!(to <= 5.6 * MBIT, "no climb from BOLA: {to}");
    }

    #[test]
    fn the_margin_is_thirty_percent_over_the_real_estimate() {
        // A real estimate of 10 Mbit/s: the throughput's rate is at most 10 / 1.3 Mbit/s, and the climb reaches it.
        let mut s = State::new();
        let mut to = 0.0;
        // Input adapted: each decision after an up-move needs a newer real sample (`up_at`), so the sample count rises.
        for k in 0..30 {
            to = decide_bps(&mut s, &Inputs { samples: k, ..inputs(5.0, Some(10.0 * MBIT), 100.0 * MBIT, floor()) });
        }
        let target = 10.0 * MBIT / MARGIN;
        assert!(to <= target * (1.0 + 1e-9), "rate {to} over 10 / 1.3 Mbit/s");
        assert!(to >= target / (1.0 + SWITCH_MIN) * (1.0 - 1e-9), "rate {to} below the margin rate: a change of 10 % is made");
    }

    #[test]
    fn a_small_change_is_not_made() {
        // The throughput is 7.69 Mbit/s; the rate held is 7.5 Mbit/s, 2.5 % below: no change under the share.
        let mut s = State { bola: false, ..held(7.5 * MBIT) };
        let to = decide_bps(&mut s, &inputs(5.0, Some(10.0 * MBIT), 100.0 * MBIT, 0.0));
        assert_eq!(to, 7.5 * MBIT);
    }

    #[test]
    fn a_cached_start_is_bounded_by_the_margin() {
        // The start is the cache over the margin; the first blind decision, on a full buffer, is at most one step above it.
        let start = 10.0 * MBIT / MARGIN;
        let mut s = State::new();
        let to = decide_bps(&mut s, &inputs(60.0, None, 100.0 * MBIT, start));
        assert!(to <= start * BLIND_STEP * (1.0 + 1e-9), "the start climbs at most one step: {to} from {start}");
    }

    #[test]
    fn an_up_move_is_capped_at_max_up_times_the_rate_held() {
        // A burst estimate of 100 Mbit/s on a 2 Mbit/s rate, a 25 s buffer: BOLA would go to ~23 Mbit/s; one decision may only
        // double the rate.
        let mut s = held(2.0 * MBIT);
        let to = decide_bps(&mut s, &inputs(25.0, Some(100.0 * MBIT), 100.0 * MBIT, 0.0));
        assert!((to - MAX_UP * 2.0 * MBIT).abs() < 1.0, "an up-move is capped at {MAX_UP}x: {to}");
    }

    #[test]
    fn a_down_move_is_not_capped() {
        // The link fell to 0.5 Mbit/s under a 20 Mbit/s rate, with a short buffer: the drop goes well below half the rate held.
        let mut s = held(20.0 * MBIT);
        let to = decide_bps(&mut s, &inputs(2.0, Some(0.5 * MBIT), 100.0 * MBIT, 0.0));
        assert!(to < 20.0 * MBIT / MAX_UP, "a drop is not limited to a share of the rate held: {to}");
    }

    #[test]
    fn without_a_measurement_the_start_is_held_not_the_floor() {
        // No real sample yet and a 3 s reserve: the throughput rule is in force, and it holds the start, not BOLA's floor.
        let start = 2.0 * MBIT;
        let mut s = State::new();
        for _ in 0..5 {
            let to = decide_bps(&mut s, &inputs(3.0, None, 100.0 * MBIT, start));
            assert_eq!(to, start, "held at the start while nothing is measured");
        }
    }

    #[test]
    fn the_continuous_bola_matches_the_discrete_argmax() {
        // Design 11.2: on a fine ladder (x1.02), the discrete argmax of the same score sits within one fine step of S*.
        let fine = 1.02_f64;
        for top in [rate(index_under((3.0 * MBIT) as i64)) as f64, rate(index_under((100.0 * MBIT) as i64)) as f64] {
            let levels = ladder(index_under(top as i64)).len();
            let (vp, gp) = bola_params(floor(), top, levels);
            let mut grid: Vec<f64> = Vec::new();
            let mut b = floor();
            while b < top {
                grid.push(b);
                b *= fine;
            }
            grid.push(top);
            for q in (0..=60).map(|x| x as f64) {
                let score = |b: f64| (vp * ((b / floor()).ln() + gp) - q) / b;
                let arg = grid.iter().copied().reduce(|a, b| if score(b) > score(a) { b } else { a }).unwrap();
                let star = bola_bps(q, floor(), top, levels);
                let gap = (arg / star).ln().abs();
                assert!(gap <= fine.ln() + 1e-9, "q={q} top={top}: argmax {arg} vs closed form {star} (ln gap {gap})");
            }
        }
    }

    #[test]
    fn an_up_move_waits_for_a_sample_taken_after_it() {
        // A burst estimate far above the rate held: one up-move per measured sample, not one per decision.
        let mut s = held(2.0 * MBIT);
        let at = |samples| Inputs { samples, ..inputs(25.0, Some(100.0 * MBIT), 100.0 * MBIT, 0.0) };
        let first = decide_bps(&mut s, &at(0));
        assert!(first > 2.0 * MBIT, "the first up-move is made: {first}");
        let second = decide_bps(&mut s, &at(0));
        assert_eq!(second, first, "no up-move before a sample taken after the last one");
        let third = decide_bps(&mut s, &at(1));
        assert!(third > second, "a sample after the up-move allows the next one: {third}");
    }

    #[test]
    fn a_filling_buffer_does_not_drop_the_rate_to_the_throughput_bound() {
        // A restart: the buffer fills from near empty (0.5, 1.0, 1.5 s) with a real estimate of 16 Mbit/s and 7 Mbit/s held.
        // The insufficient-buffer bound (0.7 · 16 · r / 3) would drop the rate; a filling buffer is not bounded by it.
        let mut s = State { ignore: 0, ..held(7.0 * MBIT) };
        for r in [0.5, 1.0, 1.5] {
            let to = decide_bps(&mut s, &inputs(r, Some(16.0 * MBIT), 100.0 * MBIT, 0.0));
            assert!(to >= 7.0 * MBIT, "a filling buffer holds the rate: {to} at reserve {r}");
        }
    }

    #[test]
    fn a_falling_buffer_is_bounded_by_the_throughput() {
        // The buffer falls 4.0 → 2.0 s with a real estimate of 3 Mbit/s and 7 Mbit/s held: the insufficient-buffer bound
        // 0.7 · 3 · 2 / 3 = 1.4 Mbit/s applies, and the rate falls below the rate held.
        let mut s = State { ignore: 0, ..held(7.0 * MBIT) };
        decide_bps(&mut s, &inputs(4.0, Some(3.0 * MBIT), 100.0 * MBIT, 0.0));
        let to = decide_bps(&mut s, &inputs(2.0, Some(3.0 * MBIT), 100.0 * MBIT, 0.0));
        assert!(to < 7.0 * MBIT, "a falling buffer drops the rate: {to}");
        assert!(to <= INSUFFICIENT_SAFETY * 3.0 * MBIT * 2.0 / 3.0 * (1.0 + 1e-9), "bounded by the buffer: {to}");
    }
}

#[cfg(test)]
mod live_case {
    use super::*;

    #[test]
    fn live_case_blind_full_buffer_climbs() {
        let mut s = State::new();
        s.rate = Some(2_173_826.0);
        s.bola = true;
        s.bola_startup = false;
        s.ignore = 0;
        let client = rate(index_under(6_600_000)) as f64;
        for (k, r) in [49.4, 49.8, 49.9, 49.8, 49.9, 49.8, 49.4, 49.9, 49.8, 49.9].iter().cycle().take(40).enumerate() {
            let i = Inputs { reserve: Some(*r), real: None, goodput: None, segment: 3.0, switch_s: crate::RESTART_S, retried: false, client, start: 1e6, samples: 0 };
            let to = decide_bps(&mut s, &i);
            let _ = (k, to);
        }
        assert!(s.rate.unwrap() > 3e6, "a full, steady buffer climbs blind: {:?}", s.rate);
    }
}
