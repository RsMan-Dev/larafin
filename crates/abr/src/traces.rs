//! Replay of real network traces through the simulator: Belgium 4G, Norway 3G, FCC. The seeded Markov link of `sim` is a
//! synthetic stand-in; this is the test the controller is judged on. Design and provenance: `ABR_TRACES`/`README.md` at the
//! data root, and the harness note in the scratchpad.
//!
//! A trace is a list of (duration, rate) segments taken at their native step. It repeats when a session outlasts it. Each
//! segment's size comes from the real per-segment sizes of Sabre's `movie.json` (`SIZE_HOOK`), not from the lognormal draw.
//! Test only: nothing here reaches the decision code.

use super::sim::{self, Policy, SizeHook};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// Wall-clock length of every session, seconds. A shorter trace repeats to fill it.
const SESSION_S: f64 = 320.0;
/// The client's ceiling and the buffer target: the values the other families of `sim` use. The start cap is not fixed: it
/// depends on the starting condition (`Start`).
const UNLIMITED: i64 = 100_000_000;
const TARGET_S: f64 = 50.0;
/// Pensieve's filter: a trace's time-weighted mean must stay under this, bit/s (`Set::mean`).
const MAX_MEAN: f64 = 6e6;
/// Pensieve's filter: the trace's minimum must stay over this, bit/s (`ABR_TRACE_MIN_MBIT` overrides it).
const DEFAULT_MIN: f64 = 0.2e6;

/// One trace: segment starts, rates (bit/s) and the total length; it repeats every `total` seconds.
#[derive(Clone)]
struct Trace {
    starts: Vec<f64>,
    rates: Vec<f64>,
    total: f64,
}

impl Trace {
    fn from_segments(segs: &[(f64, f64)]) -> Option<Trace> {
        let mut starts = Vec::new();
        let mut rates = Vec::new();
        let mut t = 0.0;
        for &(d, bps) in segs {
            if d.is_finite() && d > 0.0 && bps.is_finite() {
                starts.push(t);
                rates.push(bps.max(0.0));
                t += d;
            }
        }
        (t > 0.0).then_some(Trace { starts, rates, total: t })
    }

    /// The rate at time `t` seconds, the trace repeating.
    fn at(&self, t: f64) -> f64 {
        let x = t.rem_euclid(self.total);
        let i = self.starts.partition_point(|&s| s <= x).saturating_sub(1);
        self.rates[i]
    }

    /// The time-weighted mean rate, bit/s.
    fn mean(&self) -> f64 {
        let n = self.starts.len();
        let sum: f64 = (0..n)
            .map(|i| {
                let end = if i + 1 < n { self.starts[i + 1] } else { self.total };
                self.rates[i] * (end - self.starts[i])
            })
            .sum();
        sum / self.total
    }

    fn min(&self) -> f64 {
        self.rates.iter().copied().fold(f64::INFINITY, f64::min)
    }

    /// The bits the link carries from 0 to `t` seconds (the trace repeating).
    fn bits_until(&self, t: f64) -> f64 {
        let n = self.starts.len();
        let end_of = |i: usize| if i + 1 < n { self.starts[i + 1] } else { self.total };
        let cycle: f64 = (0..n).map(|i| self.rates[i] * (end_of(i) - self.starts[i])).sum();
        let full = (t / self.total).floor();
        let rem = t - full * self.total;
        let mut acc = full * cycle;
        for i in 0..n {
            if rem <= self.starts[i] {
                break;
            }
            acc += self.rates[i] * (end_of(i).min(rem) - self.starts[i]);
        }
        acc
    }

    /// The same trace with every rate divided by `k` (Belgium ÷4: the 4G rates brought to the ladder's scale).
    fn scaled(&self, k: f64) -> Trace {
        Trace { starts: self.starts.clone(), rates: self.rates.iter().map(|r| r / k).collect(), total: self.total }
    }
}

/// Which traces of a set are kept: all, or the even or odd indices of the filtered list (`ABR_TRACE_SPLIT`).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Split {
    All,
    Even,
    Odd,
}

impl Split {
    fn from_env() -> Split {
        match std::env::var("ABR_TRACE_SPLIT").as_deref() {
            Ok("even") => Split::Even,
            Ok("odd") => Split::Odd,
            Ok("all") | Err(_) => Split::All,
            Ok(other) => {
                println!("ABR_TRACE_SPLIT={other} inconnu : all retenu");
                Split::All
            }
        }
    }

    fn name(self) -> &'static str {
        match self {
            Split::All => "all",
            Split::Even => "even",
            Split::Odd => "odd",
        }
    }

    fn keep(self, index: usize) -> bool {
        match self {
            Split::All => true,
            Split::Even => index % 2 == 0,
            Split::Odd => index % 2 == 1,
        }
    }
}

/// The starting condition of a session, i.e. the start cap the controller gets.
#[derive(Clone, Copy)]
enum Start {
    /// First launch: no measurement is cached, so the cap is the floor rung.
    Unknown,
    /// A previous session on the same link measured it: the cap is the trace's mean over its first 30 s.
    Cached,
}

impl Start {
    fn name(self) -> &'static str {
        match self {
            Start::Unknown => "lien inconnu",
            Start::Cached => "mesure en cache",
        }
    }

    fn cap(self, trace: &Trace) -> i64 {
        match self {
            Start::Unknown => super::rate(0),
            Start::Cached => {
                let n = 300;
                let mean = (0..n).map(|i| trace.at(i as f64 * 0.1)).sum::<f64>() / n as f64;
                (mean as i64).max(super::rate(0))
            }
        }
    }
}

/// The numbers in `s`, in order (signs and exponents are not used by these files).
fn numbers(s: &str) -> Vec<f64> {
    s.split(|c: char| !(c.is_ascii_digit() || c == '.')).filter_map(|t| t.parse().ok()).collect()
}

/// The number after `key` (quoted, e.g. `"duration_ms"`) and a colon, within `text`.
fn field(text: &str, key: &str) -> Option<f64> {
    let at = text.find(key)? + key.len();
    let rest = text[at..].trim_start().strip_prefix(':')?.trim_start();
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E')))
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// A Sabre-format trace (Norway 3G, FCC): a JSON list of `{"duration_ms", "bandwidth_kbps", ...}` objects.
fn parse_sabre(text: &str) -> Option<Trace> {
    let segs: Vec<(f64, f64)> = text
        .split('{')
        .skip(1)
        .filter_map(|o| Some((field(o, "\"duration_ms\"")? / 1000.0, field(o, "\"bandwidth_kbps\"")? * 1000.0)))
        .collect();
    Trace::from_segments(&segs)
}

/// A Belgium 4G log: `unix_ms elapsed_ms lat lon bytes recv_ms` per line. Each line lasts `recv_ms` at `bytes * 8 / recv`,
/// the lines concatenated, as Pensieve's converter does (`traces/belgium/convert_mahimahi_format.py`).
fn parse_belgium(text: &str) -> Option<Trace> {
    let segs: Vec<(f64, f64)> = text
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            if f.len() < 6 {
                return None;
            }
            let bytes: f64 = f[4].parse().ok()?;
            let recv: f64 = f[5].parse().ok()?;
            (recv > 0.0).then(|| (recv / 1000.0, bytes * 8.0 / (recv / 1000.0)))
        })
        .collect();
    Trace::from_segments(&segs)
}

/// Sabre's `movie.json`: per-segment sizes at each rung, turned into factors of the rung's expected size.
struct Movie {
    seg_s: f64,
    nseg: usize,
    bitrates: Vec<f64>,
    /// `rel[j][i]`: segment `i` at rung `j` over the rung's expected size, normalised to a mean of 1 per rung.
    rel: Vec<Vec<f64>>,
}

fn parse_movie(text: &str) -> Option<Movie> {
    let seg_s = field(text, "\"segment_duration_ms\"")? / 1000.0;
    let b = &text[text.find("\"bitrates_kbps\"")?..];
    let b = &b[b.find('[')? + 1..];
    let bitrates: Vec<f64> = numbers(&b[..b.find(']')?]).into_iter().map(|k| k * 1000.0).collect();
    let s = &text[text.find("\"segment_sizes_bits\"")?..];
    let s = &s[s.find('[')? + 1..];
    let rows: Vec<Vec<f64>> = s.split(']').map(numbers).filter(|v| !v.is_empty()).collect();
    if rows.is_empty() || rows.iter().any(|r| r.len() != bitrates.len()) || seg_s <= 0.0 {
        return None;
    }
    let nseg = rows.len();
    let rel = (0..bitrates.len())
        .map(|j| {
            let raw: Vec<f64> = rows.iter().map(|r| r[j] / (bitrates[j] * seg_s)).collect();
            let mean = raw.iter().sum::<f64>() / nseg as f64;
            raw.iter().map(|x| x / mean).collect()
        })
        .collect();
    Some(Movie { seg_s, nseg, bitrates, rel })
}

impl Movie {
    /// The size factor of the segment `[start, start + d)` coded at `rate` bit/s: the rung row nearest in log, averaged over
    /// the movie's segments the span covers (the movie repeats).
    fn factor(&self, start: f64, d: f64, rate: f64) -> f64 {
        let rate = rate.max(1.0).ln();
        let j = (0..self.bitrates.len())
            .min_by(|&a, &b| (self.bitrates[a].ln() - rate).abs().total_cmp(&(self.bitrates[b].ln() - rate).abs()))
            .unwrap_or(0);
        let end = start + d.max(1e-9);
        let first = (start / self.seg_s).floor() as i64;
        let last = ((end / self.seg_s).ceil() as i64 - 1).max(first);
        let (mut sum, mut weight) = (0.0, 0.0);
        for i in first..=last {
            let a = start.max(i as f64 * self.seg_s);
            let b = end.min((i + 1) as f64 * self.seg_s);
            if b > a {
                sum += self.rel[j][i.rem_euclid(self.nseg as i64) as usize] * (b - a);
                weight += b - a;
            }
        }
        if weight > 0.0 { sum / weight } else { 1.0 }
    }
}

/// Every readable file of `dir`, parsed, in name order; the count of unreadable ones.
fn load(dir: &Path, parse: fn(&str) -> Option<Trace>) -> (Vec<Trace>, usize) {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_file())
        .collect();
    files.sort();
    let mut traces = Vec::new();
    let mut bad = 0;
    for f in files {
        match std::fs::read_to_string(&f).ok().and_then(|t| parse(&t)) {
            Some(t) => traces.push(t),
            None => bad += 1,
        }
    }
    (traces, bad)
}

/// Pensieve's filter: mean under 6 Mbit/s when `mean_cap`, and minimum over `min` when it is set.
fn keep(t: &Trace, min: Option<f64>, mean_cap: bool) -> bool {
    (!mean_cap || t.mean() < MAX_MEAN) && min.is_none_or(|m| t.min() > m)
}

/// One session's metrics.
#[derive(Clone, Copy)]
struct Session {
    /// Stalled over (stalled + played), and the stall split: within the startup window of the play, and after it (seconds).
    rebuffer: f64,
    early: f64,
    steady: f64,
    clean: bool,
    /// Stalled seconds over the true oracle's (per session), and the rung's mean over the oracle's.
    avoidable: f64,
    vs_oracle: f64,
    /// The oracle's mean rate and the link's time-average over the session, Mbit/s.
    oracle_mbit: f64,
    link_mbit: f64,
    startup: f64,
    /// Mean rung while playing, Mbit/s, and the mean |rung(i+1) - rung(i)| over the requests, Mbit/s.
    mean_mbit: f64,
    osc_mbit: f64,
    /// The linear QoE per played media second (Pensieve, Mbit/s): Σ rung·consumed − 4.3·stalled − Σ|Δrung|, over the played
    /// media; and the oracle's with the smoothness term left out (its path is not kept, so this is an upper bound).
    qoe: f64,
    qoe_oracle: f64,
    /// Real delivered bits over the played media, Mbit/s (sizes drawn, keyframes included), for the controller and the oracle.
    ctl_real: f64,
    oracle_real: f64,
    /// The delivered bits exceed what the link carries over the window (controller: session; oracle: its own last byte).
    ctl_viol: bool,
    oracle_viol: bool,
    /// The oracle's last byte over the played media: below 1 when it fills its buffer ahead of playback.
    oracle_end: f64,
}

/// Pensieve's rebuffer penalty, per second of stall (the linear QoE of Yin et al. 2015 and Pensieve).
/// The tolerance of the time invariants, seconds: two steps of the simulation grid.
const INV_TOL: f64 = 0.1;
const REBUF_PENALTY: f64 = 4.3;

/// The mean |Δ rung| between consecutive requests, from the run's request lines (`t=… request seg N rung X Mbit/s, …`).
fn oscillation(lines: &[String]) -> f64 {
    let rungs: Vec<f64> = lines
        .iter()
        .filter(|l| l.contains("request seg"))
        .filter_map(|l| l.split("rung ").nth(1)?.split(' ').next()?.parse().ok())
        .collect();
    if rungs.len() < 2 {
        return f64::NAN;
    }
    rungs.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / (rungs.len() - 1) as f64
}

/// One session's per-segment log, one TSV line per requested segment (`ABR_TRACE_SESSIONS`): the request time, the rung chosen,
/// the reserve at the request, the link's rate at the request, whether a stall starts before the next request, and the segment's
/// duration. The controller's estimate is not exposed through `Decider`, so its column is empty.
fn segment_rows(trace: &Trace, r: &sim::Run, meta: &str, idx: usize) -> String {
    let ctl = super::controller_name();
    let mut reqs: Vec<(f64, f64)> = Vec::new();
    let mut stalls: Vec<f64> = Vec::new();
    for line in &r.trace {
        let tok: Vec<&str> = line.split_whitespace().collect();
        let Some(t) = tok.first().and_then(|x| x.strip_prefix("t=")).and_then(|x| x.parse::<f64>().ok()) else { continue };
        if line.contains("request seg") {
            let held = tok.iter().position(|x| *x == "held").and_then(|p| tok.get(p + 1)).and_then(|x| x.parse::<f64>().ok());
            if let Some(held) = held {
                reqs.push((t, held));
            }
        } else if line.contains("STALL") {
            stalls.push(t);
        }
    }
    let mut out = String::new();
    for (i, &(t, held)) in reqs.iter().enumerate() {
        let next = reqs.get(i + 1).map_or(SESSION_S, |x| x.0);
        let stall = stalls.iter().any(|&x| x >= t && x < next);
        let rung = r.rungs.get(i).copied().unwrap_or(f64::NAN) / 1e6;
        let d = r.durations.get(i).copied().unwrap_or(f64::NAN);
        out.push_str(&format!(
            "{meta}\t{ctl}\t{idx}\t{t:.1}\t{rung:.3}\t\t{held:.2}\t{:.3}\t{}\t{d:.2}\n",
            trace.at(t) / 1e6,
            u8::from(stall)
        ));
    }
    out
}

/// One session. Returns its metrics and, when `want` is set, its per-segment log (see `segment_rows`).
#[allow(clippy::too_many_arguments)]
fn session(trace: &Trace, movie: &Arc<Movie>, policy: Policy, start: Start, idx: usize, meta: &str, want: bool, id: &str) -> (Session, String) {
    let m = Arc::clone(movie);
    let hook: SizeHook = Box::new(move |s, d, rate| m.factor(s, d, rate));
    sim::SIZE_HOOK.with(|h| *h.borrow_mut() = Some(hook));
    let link = |t: f64| trace.at(t);
    let r = sim::run_full_as(id, SESSION_S, start.cap(trace), &|_| UNLIMITED, TARGET_S, policy, &link, None, false);
    sim::SIZE_HOOK.with(|h| h.borrow_mut().take());
    let (avoidable, vs_oracle, oracle_mbit) = match &r.oracle {
        Some(o) => (
            r.stalled - o.stalled,
            if o.mean_rate > 0.0 { r.mean_rung / o.mean_rate } else { f64::NAN },
            o.mean_rate / 1e6,
        ),
        None => (f64::NAN, f64::NAN, f64::NAN),
    };
    let samples = (0..(SESSION_S * 2.0) as usize).map(|i| trace.at(i as f64 * 0.5));
    let link_mbit = samples.clone().sum::<f64>() / samples.count() as f64 / 1e6;
    // Only the media playback consumed counts: a segment contributes the part of it the player played.
    let played = r.played.max(1e-9);
    let (mut weighted, mut smooth, mut start_m, mut prev) = (0.0f64, 0.0f64, 0.0f64, None::<f64>);
    for (&d, &rung) in r.durations.iter().zip(r.rungs.iter()) {
        let consumed = (played - start_m).clamp(0.0, d);
        if consumed <= 0.0 {
            break;
        }
        let q = rung / 1e6;
        weighted += q * consumed;
        if let Some(p) = prev {
            smooth += (q - p).abs();
        }
        prev = Some(q);
        start_m += d;
    }
    let qoe = (weighted - REBUF_PENALTY * r.stalled - smooth) / played;
    // Real bits: every requested segment but the last (which may still be in flight) at its rung, keyframes and size draw.
    let kp = sim::key_penalty();
    let n = r.durations.len();
    let (mut ctl_bits, mut start_m) = (0.0f64, 0.0f64);
    for (i, (&d, &rung)) in r.durations.iter().zip(r.rungs.iter()).enumerate() {
        if i + 1 < n {
            ctl_bits += rung * (d + kp) * movie.factor(start_m, d, rung);
        }
        start_m += d;
    }
    let ctl_viol = ctl_bits > 1.02 * trace.bits_until(SESSION_S) + 1e6;
    // Time invariants: the controller's session is its start, its played and its stalled time; the oracle's end is its start,
    // its stalled time and the media it consumed. A session that never started has no start time: it played and stalled nothing.
    let ctl_gap = if r.startup.is_nan() {
        r.played + r.stalled
    } else {
        (SESSION_S - (r.startup + r.played + r.stalled)).abs()
    };
    assert!(ctl_gap <= INV_TOL, "[{id}] controller time invariant broken: gap {ctl_gap:.3} s (startup {:.2}, played {:.2}, stalled {:.2})", r.startup, r.played, r.stalled);
    if let Some(o) = &r.oracle {
        let gap = (o.end - (o.startup + o.stalled + o.consumed)).abs();
        assert!(gap <= INV_TOL, "[{id}] oracle time invariant broken: gap {gap:.3} s (end {:.2}, startup {:.2}, stalled {:.2}, consumed {:.2})", o.end, o.startup, o.stalled, o.consumed);
    }
    let (oracle_real, oracle_viol) = match &r.oracle {
        Some(o) => (o.bits / played / 1e6, o.bits > trace.bits_until(o.end) * 1.01 + 1e6),
        None => (f64::NAN, false),
    };
    let qoe_oracle = match &r.oracle {
        Some(o) => o.mean_rate / 1e6 - REBUF_PENALTY * o.stalled / played,
        None => f64::NAN,
    };
    let sess = Session {
        qoe,
        qoe_oracle,
        ctl_real: ctl_bits / played / 1e6,
        oracle_end: r.oracle.as_ref().map_or(f64::NAN, |o| o.end / played),
        oracle_real,
        ctl_viol,
        oracle_viol,
        rebuffer: r.stalled / (r.stalled + r.played).max(1e-9),
        early: r.early,
        steady: r.stalled - r.early,
        clean: r.stalled == 0.0,
        avoidable,
        vs_oracle,
        oracle_mbit,
        link_mbit,
        startup: r.startup,
        mean_mbit: r.mean_rung / 1e6,
        osc_mbit: oscillation(&r.trace),
    };
    let text = if want { segment_rows(trace, &r, meta, idx) } else { String::new() };
    (sess, text)
}

/// Plays every trace under `policy`, spread over up to 8 threads (the size hook is per thread).
fn run_all(traces: &[Trace], movie: &Arc<Movie>, policy: Policy, start: Start, tag: &str, meta: &str, segs: Option<&Mutex<String>>) -> Vec<Session> {
    let next = AtomicUsize::new(0);
    let out = Mutex::new(Vec::with_capacity(traces.len()));
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(trace) = traces.get(i) else { break };
                    let (sess, text) = session(trace, movie, policy, start, i, meta, segs.is_some(), &format!("trace-{tag}-{i}"));
                    out.lock().unwrap().push(sess);
                    if let Some(buf) = segs {
                        buf.lock().unwrap().push_str(&text);
                    }
                }
            });
        }
    });
    out.into_inner().unwrap()
}

/// The p-quantile (nearest rank) of the finite values of `v`; NaN when there are none.
fn quantile(v: impl Iterator<Item = f64>, p: f64) -> f64 {
    let mut v: Vec<f64> = v.filter(|x| x.is_finite()).collect();
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[((p * v.len() as f64).ceil() as usize).clamp(1, v.len()) - 1]
}

fn mean(v: impl Iterator<Item = f64>) -> f64 {
    let v: Vec<f64> = v.filter(|x| x.is_finite()).collect();
    if v.is_empty() { f64::NAN } else { v.iter().sum::<f64>() / v.len() as f64 }
}

/// A data set: its folder under `ABR_TRACES`, its parser, its minimum filter (None: no minimum), whether the mean filter
/// applies, and the divisor of its rates (Belgium ÷4 brings the 4G rates to the ladder's scale before the filter).
struct Set {
    label: &'static str,
    dir: &'static str,
    parse: fn(&str) -> Option<Trace>,
    min: fn(f64) -> Option<f64>,
    mean: bool,
    scale: f64,
}

fn with_min(min: f64) -> Option<f64> {
    Some(min)
}

fn no_min(_: f64) -> Option<f64> {
    None
}

/// Belgium is kept three ways: with Pensieve's full filter (it removes every trace: none has a mean under 6 Mbit/s, and 31 of
/// 40 hold a 0 kbit/s sample), without any filter, and ÷4 with the mean filter only: after the division 10 traces have a mean
/// under 6 Mbit/s, and the 0.2 Mbit/s minimum would still remove every trace, so it is dropped for this variant.
const SETS: [Set; 6] = [
    Set { label: "norway-3g (Riiser 2013, copie Sabre)", dir: "norway-3g", parse: parse_sabre, min: with_min, mean: true, scale: 1.0 },
    Set { label: "norway-3g sans seuil minimal", dir: "norway-3g", parse: parse_sabre, min: no_min, mean: true, scale: 1.0 },
    Set { label: "belgium-4g (filtre Pensieve complet)", dir: "belgium-4g/raw", parse: parse_belgium, min: with_min, mean: true, scale: 1.0 },
    Set { label: "belgium-4g SANS filtre", dir: "belgium-4g/raw", parse: parse_belgium, min: no_min, mean: false, scale: 1.0 },
    Set { label: "belgium-4g ÷4 (débits/4, moyenne < 6, sans min)", dir: "belgium-4g/raw", parse: parse_belgium, min: no_min, mean: true, scale: 4.0 },
    Set { label: "fcc-sd (FCC, copie Sabre)", dir: "fcc-sd", parse: parse_sabre, min: with_min, mean: true, scale: 1.0 },
];

/// The quantile and the mean of a column, for the summary cells.
fn q(v: &[f64], p: f64) -> f64 {
    quantile(v.iter().copied(), p)
}

/// Replays every set under the controller `ABR_CONTROLLER` selects, for Fixed 3, Fixed 6 and Progressive, under two starting
/// conditions (`Start`). One process runs one controller (the choice is static): run it once per controller. With
/// `ABR_TRACE_TSV=<file>`, one row per (set, start, policy) is also written there, to be ranked across controllers.
#[test]
fn trace_replay() {
    let Some(root) = std::env::var_os("ABR_TRACES") else {
        println!("trace_replay ignoré : ABR_TRACES non défini");
        return;
    };
    let root = PathBuf::from(root);
    let ctl = super::controller_name();
    let split = Split::from_env();
    let tag = format!("{ctl}/{}", split.name());
    let min_bps = std::env::var("ABR_TRACE_MIN_MBIT")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
        .map_or(DEFAULT_MIN, |m| m * 1e6);
    let limit: Option<usize> = std::env::var("ABR_TRACE_LIMIT").ok().and_then(|v| v.parse().ok());
    let movie = Arc::new(
        parse_movie(&std::fs::read_to_string(root.join("movie-bbb/movie.json")).expect("movie-bbb/movie.json"))
            .expect("movie.json: tailles de segments illisibles"),
    );
    println!(
        "[{tag}] trace_replay: session {SESSION_S} s, plafond client illimité, buffer cible {TARGET_S} s, départ : « lien inconnu » = palier plancher {:.3} Mbit/s, « mesure en cache » = moyenne des 30 premières secondes de la trace ; filtre moyenne < 6 Mbit/s, minimum > {:.2} Mbit/s ; tailles VBR : movie.json de Sabre ({} segments de {} s, {} paliers) ; QoE linéaire = Σ débit·durée − 4,3·coupure − Σ|Δdébit| (Mbit/s, par seconde lue)",
        super::rate(0) as f64 / 1e6,
        min_bps / 1e6,
        movie.nseg,
        movie.seg_s,
        movie.bitrates.len()
    );
    let policies = [Policy::Fixed(3.0), Policy::Fixed(6.0), Policy::Progressive];
    let seg_path = std::env::var_os("ABR_TRACE_SESSIONS").filter(|p| !p.is_empty());
    let seg_out = Mutex::new(String::new());
    let seg_ref = seg_path.as_ref().map(|_| &seg_out);
    let starts = [Start::Unknown, Start::Cached];
    let mut tsv: Vec<String> = vec![
        "controleur\tjeu\tdepart\tpolitique\tn\tcoupure_p50\tcoupure_p90\tcoupure_moy\tsans_coupure\tdebut_p50\tlecture_p50\tevitable_p50\tevitable_p90\tevitable_moy\tdemarrage_p50\tdebit_moy\toscillation_moy\toracle_p50\tlien_p50\tqoe_p10\tqoe_p50\tqoe_moy\tqoe_oracle_p50\tqoe_oracle_moy\tratio_qoe_moy\tratio_moyennes".to_owned(),
    ];
    for set in &SETS {
        let (all, bad) = load(&root.join(set.dir), set.parse);
        let total = all.len();
        let kept: Vec<Trace> = all
            .into_iter()
            .map(|t| t.scaled(set.scale))
            .filter(|t| keep(t, (set.min)(min_bps), set.mean))
            .collect();
        let mut kept: Vec<Trace> = kept.into_iter().enumerate().filter(|(i, _)| split.keep(*i)).map(|(_, t)| t).collect();
        let short = kept.iter().filter(|t| t.total < SESSION_S).count();
        if let Some(n) = limit {
            kept.truncate(n);
        }
        println!(
            "[{tag}] {}: {} traces après filtre sur {total} lues ({bad} illisibles) ; {short} plus courtes que {SESSION_S} s (bouclées) ; {} rejouées",
            set.label,
            kept.len(),
            kept.len()
        );
        if kept.is_empty() {
            continue;
        }
        println!(
            "[{tag}] {:<42} {:<15} {:<11} {:>4} | coupure p50 p90 moy | sans c. | coup. début p50 s | coup. lecture p50 s | évitable s p50 p90 moy | démarr. p50 s | débit M | oscill. M | oracle M p50 | lien M p50 | oracle>1,5×lien | palier/oracle p50 moy | QoE p10 p50 moy | QoE oracle p50 moy | ratio QoE moy | ratio des moy.",
            "jeu", "départ", "politique", "n"
        );
        for start in starts {
            for policy in policies {
                let s = run_all(&kept, &movie, policy, start, &format!("{}-{}-{}", set.dir.replace('/', "_"), start.name().replace(' ', "_"), policy.name()), &format!("{}\t{}\t{}", set.label, start.name(), policy.name()), seg_ref);
                let col = |f: fn(&Session) -> f64| -> Vec<f64> { s.iter().map(f).collect() };
                let reb = col(|x| x.rebuffer * 100.0);
                let early = col(|x| x.early);
                let steady = col(|x| x.steady);
                let avo = col(|x| x.avoidable);
                let startup = col(|x| x.startup);
                let mean_mbit = col(|x| x.mean_mbit);
                let osc = col(|x| x.osc_mbit);
                let om = col(|x| x.oracle_mbit);
                let lm = col(|x| x.link_mbit);
                let ratio = col(|x| x.vs_oracle);
                let qoe = col(|x| x.qoe);
                let qoe_o = col(|x| x.qoe_oracle);
                let qratio: Vec<f64> = s.iter().filter(|x| x.qoe_oracle > 0.05).map(|x| x.qoe / x.qoe_oracle).collect();
                let clean = 100.0 * s.iter().filter(|x| x.clean).count() as f64 / s.len() as f64;
                let over = s.iter().filter(|x| x.oracle_mbit > 1.5 * x.link_mbit).count();
                let ratio_of_means = mean(qoe.iter().copied()) / mean(qoe_o.iter().copied());
                let real_ctl = col(|x| x.ctl_real);
                let real_ora = col(|x| x.oracle_real);
                let viol_ctl = s.iter().filter(|x| x.ctl_viol).count();
                let viol_ora = s.iter().filter(|x| x.oracle_viol).count();
                println!(
                    "[{tag}] {:<42} {:<15} {:<11} {:>4} | {:>6.2}% {:>6.2}% {:>6.2}% | {clean:>5.1}% | {:>8.2} | {:>8.2} | {:>6.2} {:>6.2} {:>6.2} | {:>6.2} | {:>5.2} | {:>5.2} | {:>5.2} | {:>5.2} | {:>3} | {:>5.2} {:>5.2} | {:>6.2} {:>6.2} {:>6.2} | {:>6.2} {:>6.2} | {:>5.2} | {:>5.2} | réel ctl {:>5.2} ora {:>5.2} | viol ctl {:>3} ora {:>3} | fin/lu ora {:>5.2}",
                    set.label,
                    start.name(),
                    policy.name(),
                    s.len(),
                    q(&reb, 0.5),
                    q(&reb, 0.9),
                    mean(reb.iter().copied()),
                    q(&early, 0.5),
                    q(&steady, 0.5),
                    q(&avo, 0.5),
                    q(&avo, 0.9),
                    mean(avo.iter().copied()),
                    q(&startup, 0.5),
                    mean(mean_mbit.iter().copied()),
                    mean(osc.iter().copied()),
                    q(&om, 0.5),
                    q(&lm, 0.5),
                    over,
                    q(&ratio, 0.5),
                    mean(ratio.iter().copied()),
                    q(&qoe, 0.1),
                    q(&qoe, 0.5),
                    mean(qoe.iter().copied()),
                    q(&qoe_o, 0.5),
                    mean(qoe_o.iter().copied()),
                    mean(qratio.iter().copied()),
                    ratio_of_means,
                    mean(real_ctl.iter().copied()),
                    mean(real_ora.iter().copied()),
                    viol_ctl,
                    viol_ora,
                    q(&col(|x| x.oracle_end), 0.5),
                );
                tsv.push(format!(
                    "{ctl}\t{}\t{}\t{}\t{}\t{:.3}\t{:.3}\t{:.3}\t{clean:.1}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}\t{:.3}",
                    set.label,
                    start.name(),
                    policy.name(),
                    s.len(),
                    q(&reb, 0.5),
                    q(&reb, 0.9),
                    mean(reb.iter().copied()),
                    q(&early, 0.5),
                    q(&steady, 0.5),
                    q(&avo, 0.5),
                    q(&avo, 0.9),
                    mean(avo.iter().copied()),
                    q(&startup, 0.5),
                    mean(mean_mbit.iter().copied()),
                    mean(osc.iter().copied()),
                    q(&om, 0.5),
                    q(&lm, 0.5),
                    q(&qoe, 0.1),
                    q(&qoe, 0.5),
                    mean(qoe.iter().copied()),
                    q(&qoe_o, 0.5),
                    mean(qoe_o.iter().copied()),
                    mean(qratio.iter().copied()),
                    ratio_of_means,
                ));
            }
        }
    }
    if let Some(path) = std::env::var_os("ABR_TRACE_TSV").filter(|p| !p.is_empty()) {
        match std::fs::write(&path, tsv.join("\n") + "\n") {
            Ok(()) => println!("[{tag}] TSV écrit : {}", path.to_string_lossy()),
            Err(e) => println!("[{tag}] TSV non écrit ({}) : {e}", path.to_string_lossy()),
        }
    }
    if let Some(path) = seg_path {
        let text = "jeu\tdepart\tpolitique\tcontroleur\ttrace\tt_s\tpalier_mbit\testimation\treserve_s\tlien_mbit\tcoupure\tduree_s\n".to_owned() + &seg_out.lock().unwrap();
        match std::fs::write(&path, text) {
            Ok(()) => println!("[{tag}] segments écrits : {}", path.to_string_lossy()),
            Err(e) => println!("[{tag}] segments non écrits ({}) : {e}", path.to_string_lossy()),
        }
    }
}

/// Diagnostic (`ABR_TRACE_PROBE=1`): one session per trace of the first set, printed with the oracle's timing next to the link
/// integral, to check where the oracle's bits per played second come from.
#[test]
fn probe_oracle() {
    if std::env::var_os("ABR_TRACE_PROBE").is_none() {
        return;
    }
    let Some(root) = std::env::var_os("ABR_TRACES") else { return };
    let root = PathBuf::from(root);
    let movie = Arc::new(parse_movie(&std::fs::read_to_string(root.join("movie-bbb/movie.json")).unwrap()).unwrap());
    let (all, _) = load(&root.join("fcc-sd"), parse_sabre);
    for (i, trace) in all.iter().filter(|t| keep(t, Some(DEFAULT_MIN), true)).take(4).enumerate() {
        let m = Arc::clone(&movie);
        sim::SIZE_HOOK.with(|h| *h.borrow_mut() = Some(Box::new(move |s, d, r| m.factor(s, d, r))));
        let link = |t: f64| trace.at(t);
        let r = sim::run_full_as(&format!("probe-{i}"), SESSION_S, super::rate(0), &|_| UNLIMITED, TARGET_S, Policy::Fixed(3.0), &link, None, false);
        sim::SIZE_HOOK.with(|h| h.borrow_mut().take());
        let o = r.oracle.as_ref().unwrap();
        let link_end = trace.bits_until(o.end) / 1e6;
        println!(
            "[probe] trace {i}: lecture {:.1} s, coupure ctl {:.1} s (début {:.1}), démarrage {:.1} s | oracle : fin {:.1} s, coupure {:.1} s, bits {:.1} M, débit moyen nominal {:.2} M ; lien ∫[0,fin] {:.1} M (moyenne {:.2} M) ; lien ∫[0,320] moyenne {:.2} M",
            r.played,
            r.stalled,
            r.early,
            r.startup,
            o.end,
            o.stalled,
            o.bits / 1e6,
            o.mean_rate / 1e6,
            link_end,
            link_end / o.end,
            trace.bits_until(SESSION_S) / SESSION_S / 1e6,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sabre_trace_is_its_segments_in_order_and_repeats() {
        let t = parse_sabre(r#"[{"duration_ms": 1000, "bandwidth_kbps": 2000, "latency_ms": 20}, {"duration_ms": 2000, "bandwidth_kbps": 500, "latency_ms": 20}]"#)
            .expect("parsed");
        assert_eq!(t.total, 3.0);
        assert_eq!(t.at(0.5), 2e6);
        assert_eq!(t.at(1.5), 0.5e6);
        assert_eq!(t.at(3.5), 2e6, "the trace repeats");
        assert!((t.mean() - (2e6 + 2.0 * 0.5e6) / 3.0).abs() < 1.0);
        assert_eq!(t.min(), 0.5e6);
    }

    #[test]
    fn a_belgium_line_is_bytes_over_its_receive_time() {
        let t = parse_belgium("1450434367618 148 51.05 3.70 57964 148\n1450434368618 1148 51.05 3.70 2256552 1000\n").expect("parsed");
        assert!((t.rates[0] - 57964.0 * 8.0 / 0.148).abs() < 1.0);
        assert!((t.rates[1] - 2256552.0 * 8.0 / 1.0).abs() < 1.0);
        assert_eq!(t.starts, vec![0.0, 0.148]);
    }

    #[test]
    fn the_filter_is_pensieves_and_its_minimum_can_be_lifted() {
        let low = Trace::from_segments(&[(1.0, 0.0), (1.0, 2e6)]).unwrap();
        assert!(!keep(&low, Some(DEFAULT_MIN), true), "a zero second fails the minimum");
        assert!(keep(&low, None, true), "without the minimum only the mean counts");
        let high = Trace::from_segments(&[(1.0, 7e6)]).unwrap();
        assert!(!keep(&high, None, true), "a mean of 7 Mbit/s fails");
        assert!(keep(&high, None, false), "and passes when the mean filter is off");
    }

    #[test]
    fn the_split_keeps_even_or_odd_indices_and_all_keeps_everything() {
        assert!(Split::Even.keep(0) && !Split::Even.keep(1) && Split::Even.keep(2));
        assert!(!Split::Odd.keep(0) && Split::Odd.keep(1));
        assert!(Split::All.keep(7));
    }

    #[test]
    fn the_link_integral_repeats_and_is_exact_at_the_steps() {
        let t = Trace::from_segments(&[(1.0, 2e6), (2.0, 0.5e6)]).unwrap();
        assert!((t.bits_until(0.5) - 1e6).abs() < 1e-6);
        assert!((t.bits_until(1.0) - 2e6).abs() < 1e-6);
        assert!((t.bits_until(2.0) - 2.5e6).abs() < 1e-6);
        assert!((t.bits_until(3.0) - 3e6).abs() < 1e-6);
        assert!((t.bits_until(4.0) - 5e6).abs() < 1e-6, "one cycle plus one second");
    }

    #[test]
    fn the_movie_factors_average_to_one_per_rung_and_follow_the_segments() {
        let movie = parse_movie(
            r#"{"segment_duration_ms": 3000, "bitrates_kbps": [ 1000, 2000 ],
                "segment_sizes_bits": [ [ 3000000, 6000000 ], [ 6000000, 12000000 ] ]}"#,
        )
        .expect("parsed");
        assert_eq!(movie.nseg, 2);
        // Rung 0: sizes over the expected 3 Mbit are 1 and 2, normalised to mean 1: 2/3 and 4/3.
        assert!((movie.rel[0][0] - 2.0 / 3.0).abs() < 1e-9);
        assert!((movie.factor(0.0, 3.0, 1e6) - 2.0 / 3.0).abs() < 1e-9);
        // A 6 s segment spans both movie segments: the mean of their factors.
        assert!((movie.factor(0.0, 6.0, 2e6) - 1.0).abs() < 1e-9);
        // It repeats: the third movie segment is the first.
        assert!((movie.factor(6.0, 3.0, 1e6) - 2.0 / 3.0).abs() < 1e-9);
    }
}
