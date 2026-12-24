//! What the player receives and holds. The requests and deliveries of a stream become samples of the link (the bytes over
//! the time the request spacing says they took), a real estimate from the fresh ones, and the reserve: the seconds the player
//! holds past its position.

use std::collections::VecDeque;
use std::time::Instant;


/// A delivery under this many bytes is too small to measure a link.
pub const SAMPLE_MIN: usize = 32_000;
/// A request this far from the furthest one asked is a seek: the reserve starts again from it.
pub const SEEK: f64 = 6.0;
/// A reserve over this many seconds is safe: a first long wait of the player is taken for its habit, not for a fall.
const SAFE_S: f64 = 25.0;
/// The media seconds of real samples the fast estimate reads (about three segments).
const FAST_SECONDS: f64 = 9.0;
/// The media seconds of real samples kept (the safety window).
const REAL_SECONDS: f64 = 30.0;
/// Real samples older than this, seconds, are expired: an old capacity cannot block a probe forever. It is the span of the
/// player's own target window, so the reserve and the link are judged over the same time.
pub const REAL_MAX_AGE: f64 = 120.0;
/// The latency fit's deliveries: at least `FIT_MIN`, the last `FIT_KEPT`. Its link is never past `FIT_MAX_GAIN` times the
/// samples' mean, since a fit on noisy points is bounded.
const FIT_MIN: usize = 4;
const FIT_KEPT: usize = 20;
const FIT_MAX_GAIN: f64 = 8.0;
/// The goodput's deliveries: the last `GOODPUT_S` of media, at least `GOODPUT_MIN` of them.
const GOODPUT_S: f64 = 15.0;
const GOODPUT_MIN: usize = 3;
/// How long a paced sample stands as evidence of the link, seconds.
const LOWER_MAX_AGE: f64 = 30.0;
/// An interval under this many seconds is no measurement.
const MIN_INTERVAL: f64 = 0.05;
/// The segment duration a stream starts with, seconds (`lib::SEGMENT_SECONDS`).
const SEGMENT: f64 = crate::SEGMENT_SECONDS as f64;

/// The seconds the player holds past its position: the furthest segment asked, less the position now. The position moves on
/// while playing since the last report, but never past what was served: a stalled or paused player holds what it had.
pub fn reserve(requested: f64, position: f64, since_report: f64, paused: bool) -> f64 {
    let now = if paused { position } else { (position + since_report).min(requested) };
    (requested - now).max(0.0)
}

/// How a player holds its reserve: up to where it fills, and where it asks again. Each device has its own (Android TV holds
/// 50 s, or fills to 120 or 240 s and asks again at 50 or 80, as its settings say), so both are learnt from its requests.
#[derive(Clone, Copy, Debug, Default)]
pub struct Player {
    /// The most seconds held at a request.
    full: f64,
    /// The reserve at which the full player asks again; None until seen.
    pub again: Option<f64>,
    last: Option<f64>,
    /// The requests in a row at the same full reserve.
    steady: u32,
}

impl Player {
    /// The change of the reserve, as a share of a segment, under which two requests found it the same.
    const SAME: f64 = 0.1;
    /// The requests in a row at a same reserve that show where the player holds it: a link just as fast as the stream does not
    /// keep it that still.
    const STEADY: u32 = 3;

    /// A request came with `r` seconds held. True when the player had waited, full, before it: its delay says nothing of the
    /// link. A reserve that fell from full to anywhere but `again` is a fall of the link.
    pub(crate) fn asked(&mut self, r: f64, seg: f64) -> bool {
        let Some(before) = self.last.replace(r) else {
            self.full = r;
            return false;
        };
        if r > self.full + seg / 2.0 {
            // Still filling: the player holds more than it was thought to.
            (self.again, self.steady) = (None, 0);
        }
        let was_full = before >= self.full - seg;
        self.full = self.full.max(r);
        if (r - before).abs() <= Self::SAME * seg && r >= self.full - seg / 2.0 {
            self.steady += 1;
            if self.steady >= Self::STEADY {
                self.again = Some(r);
            }
            return true;
        }
        self.steady = 0;
        // Full, then far lower: a player that lets its reserve run down. The first time, only while the reserve is safe.
        let fell = was_full && r < before - seg;
        let idle = fell && match self.again {
            Some(again) => (r - again).abs() <= seg && again < self.full - seg,
            None => r >= SAFE_S,
        };
        if idle {
            self.again.get_or_insert(r);
        }
        idle || (self.again.is_some() && r >= self.full - 2.0 * seg)
    }

    /// The seconds the player fills to, once seen.
    pub fn fills_to(&self) -> Option<f64> {
        self.again.map(|_| self.full)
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

/// The measurement of one stream.
pub struct Link {
    /// Whether the persisted window was read, once per stream.
    pub loaded: bool,
    /// The persisted window's mean at the stream's start.
    pub seed: Option<f64>,
    /// The end of the furthest segment asked, seconds on the file's timeline.
    pub requested: Option<f64>,
    /// The end of the furthest segment delivered: the buffer counts only what was served.
    pub served: Option<f64>,
    /// The last progress report: (wall time, position seconds, paused).
    pub position: Option<(Instant, f64, bool)>,
    /// The duration of the segment asked last, seconds.
    pub segment: f64,
    /// The last delivery, awaiting the request that measures it.
    prev: Option<Prev>,
    /// The last sample taken, real or a lower bound: for the logs and the start.
    pub last_bps: Option<f64>,
    /// Whether a real sample was measured in this stream (`end` reports it).
    pub delivered: bool,
    /// The last request's index and arrival, awaiting its delivery.
    pub pending: Option<(i64, Instant)>,
    /// How the player holds its reserve, learnt from its requests.
    pub player: Player,
    /// The index of the last request, to recognize a retry of it.
    pub last_index: Option<i64>,
    /// Retries since the last decision: each is a stall signal.
    pub retries: u32,
    /// The index whose body began to be delivered, if any. A repeat for it means the link failed to carry it; a repeat for an
    /// index whose body never started means the server was late, which is no stall signal.
    pub body_started: Option<i64>,
    /// The instant of the last real (unpaced) sample.
    pub last_real: Option<Instant>,
    /// The number of real samples kept so far, never reset: the rules count the segments measured since an up-move by it.
    pub real_samples: u64,
    /// The most recent paced sample, a lower bound on the link, bit/s, and when it was taken.
    pub lower: Option<(f64, Instant)>,
    /// A report of a pause came since the last request. The player resumes with a report of playing, so the pause is
    /// remembered here until the request that follows it.
    paused_seen: bool,
    /// The real samples over the last `REAL_SECONDS` of media, each with its instant. The bytes and receive seconds are kept so
    /// the estimate can weight each sample by its bytes. (bit/s, media seconds, instant, bytes, receive seconds.)
    recent: VecDeque<(f64, f64, Instant, f64, f64)>,
    /// The last real deliveries as (bytes, receive seconds, instant), for the latency fit.
    timed: VecDeque<(f64, f64, Instant)>,
}

impl Link {
    pub fn new() -> Self {
        Link {
            loaded: false,
            seed: None,
            requested: None,
            served: None,
            position: None,
            segment: SEGMENT,
            prev: None,
            last_bps: None,
            delivered: false,
            pending: None,
            player: Player::default(),
            last_index: None,
            retries: 0,
            body_started: None,
            last_real: None,
            real_samples: 0,
            lower: None,
            paused_seen: false,
            recent: VecDeque::new(),
            timed: VecDeque::new(),
        }
    }

    /// The seconds the player holds past its position now; None before its first report.
    pub fn reserve(&self, now: Instant) -> Option<f64> {
        let (at, position, paused) = self.position?;
        let since = now.duration_since(at).as_secs_f64();
        // Before the first delivery the furthest request stands in for it.
        Some(reserve(self.served.or(self.requested)?, position, since, paused))
    }

    /// The bytes-weighted throughput of the real samples of age at most `REAL_MAX_AGE` (among the last `REAL_SECONDS` of
    /// media), bit/s: Σ bytes · 8 / Σ receive seconds. A small segment's burst then counts for its bytes, not as one sample of
    /// many. None when none is that fresh.
    pub fn measured_recent(&self, now: Instant) -> Option<f64> {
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
        // The last `FAST_SECONDS` of media, weighted the same way, see a link that fell long before the whole window does.
        // It only lowers the estimate: the lower of the two is kept. Each delivery's round trip is taken off it when the fit
        // found one.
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
        let fast = (ft > 0.0).then_some(fb * 8.0 / ft);
        Some(fast.map_or(slow, |f| slow.min(f)))
    }

    /// The link from the fresh real deliveries, bit/s, and the round trip, seconds: receive = latency + bytes / link, fitted by
    /// least squares over segments of different sizes. None with fewer than `FIT_MIN` of them, sizes too alike (max under
    /// twice the min), or a fit that is no latency model (a slope or latency below zero).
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
        (slope > 0.0 && latency >= 0.0).then_some((8.0 / slope, latency))
    }

    /// The goodput of the last fresh real deliveries, bit/s: their bytes over their receive time, the round trip included, so a
    /// small segment reads low. None with fewer than `GOODPUT_MIN` of them over `GOODPUT_S` of media.
    pub fn goodput(&self, now: Instant) -> Option<f64> {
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
        (count >= GOODPUT_MIN && receive > 0.0).then_some(bytes * 8.0 / receive)
    }

    /// The throughput, bit/s, for the logs: the last sample's, else the persisted average's.
    pub fn estimate(&self) -> Option<f64> {
        self.last_bps.or(self.seed)
    }

    /// What the link is known to carry now, bit/s: the larger of the fresh real estimate and the last paced sample, a lower
    /// bound, while it is recent. None when neither is fresh: unknown, which is no evidence either way.
    pub fn carries(&self, now: Instant) -> Option<f64> {
        let real = self.measured_recent(now);
        let lower = self.lower.filter(|(_, at)| now.duration_since(*at).as_secs_f64() <= LOWER_MAX_AGE).map(|(bps, _)| bps);
        match (real, lower) {
            (Some(r), Some(l)) => Some(r.max(l)),
            (r, l) => r.or(l),
        }
    }

    /// A progress report: the player's position, in seconds.
    pub fn report(&mut self, now: Instant, position: f64, paused: bool) {
        self.paused_seen |= paused;
        self.position = Some((now, position, paused));
    }

    /// Segment `index` was delivered, its end `end` on the file's timeline and its first body byte polled at `body_at`. Only the
    /// request made for `index` itself is its pair (`asked`): a segment under `SAMPLE_MIN` is not measured.
    pub fn delivered_to(&mut self, index: i64, end: f64, body_at: Instant, bytes: usize) {
        // The body of this segment began to reach the device: any size counts.
        self.body_started = Some(index);
        // The buffer counts what was served: this segment's end, whatever its size.
        self.served = Some(self.served.map_or(end, |s| s.max(end)));
        if bytes < SAMPLE_MIN {
            return;
        }
        if let Some((asked, arrived)) = self.pending
            && asked == index
        {
            self.delivered = true;
            self.prev = Some(Prev { index, bytes, arrived, body_at });
        }
    }

    /// Records a request for segment `start..end`. A request far from the furthest one asked is a seek: what was served is
    /// before it, and nothing after it is served yet. Returns whether it is a seek.
    pub fn requested(&mut self, start: f64, end: f64) -> bool {
        let seek = !self.requested.is_some_and(|r| (start - r).abs() <= SEEK);
        self.requested = Some(match self.requested {
            Some(r) if !seek => r.max(end),
            _ => {
                if seek {
                    self.served = None;
                }
                end
            }
        });
        seek
    }

    /// Clears the fresh samples of a stall: the link is measured again from the stall's end.
    pub fn stalled(&mut self) {
        self.recent.clear();
        self.timed.clear();
    }

    /// Segment `index` of `seg` seconds is asked at `now`. Its sample is that of the segment asked before, delivered, when this
    /// is the next one in sequence:
    ///
    /// * throughput = bytes / (arrival(n+1) - arrival(n) - server_wait(n)), the receive time of n, which is what the request for
    ///   n+1 waits for; a denominator under `MIN_INTERVAL` is no sample;
    /// * a paced request (the reserve near the target, or the request a whole segment after the last one while paused) gives a
    ///   lower bound: it may raise the estimate, it is never kept as a real sample;
    /// * a repeated request for `index` is no sample, and no change to the pending delivery's sample; it is a retry (a stall
    ///   signal) only when the body of `index` had begun to be delivered and the reserve is short (unknown, or under two
    ///   segments): a repeat for a body that never started means the server was late, not the link.
    ///
    /// Returns the real sample's throughput, bit/s, when there is one.
    pub fn asked(&mut self, device: &str, now: Instant, index: i64, seg: f64) -> Option<f64> {
        if self.last_index == Some(index) {
            // The player does not hold the segment it asks again: its length comes off what was served, but no further back
            // than the segment's own start. The delivery that follows sets it again.
            let start = index as f64 * seg;
            if let Some(served) = self.served.filter(|&s| s > start) {
                self.served = Some((served - seg).max(start));
            }
            // A repeat is a stall signal only when the link failed to carry the segment's body, and the reserve is short: the
            // body had begun, and the reserve is unknown or under two segments. A player that switches variant asks the last
            // segment again with a healthy reserve, which is no stall.
            let reserve = self.reserve(now);
            let link = self.body_started == Some(index) && reserve.is_none_or(|r| r < 2.0 * self.segment);
            if link {
                self.retries += 1;
            }
            tracing::info!(device, index, link, reserve = ?reserve, "adaptive bitrate: segment asked again");
            self.pending = Some((index, now));
            return None;
        }
        self.last_index = Some(index);
        let reserve = self.reserve(now);
        let full = reserve.is_some_and(|r| self.player.asked(r, seg));
        let prev_seg = self.segment;
        self.segment = seg;
        let prev = self.prev.take();
        self.pending = Some((index, now));
        // A pause since the last request, or one still in force, makes this request's wait the pause's.
        let paused_since = std::mem::take(&mut self.paused_seen) || self.position.is_some_and(|(_, _, paused)| paused);
        let p = prev.filter(|p| p.index == index - 1)?;
        let server_wait = p.body_at.saturating_duration_since(p.arrived).as_secs_f64();
        let interval = now.saturating_duration_since(p.arrived).as_secs_f64();
        let receive = now.saturating_duration_since(p.body_at).as_secs_f64();
        if receive < MIN_INTERVAL {
            return None;
        }
        let bps = p.bytes as f64 * 8.0 / receive;
        self.last_bps = Some(bps);
        tracing::trace!(device, bps, interval, server_wait, "adaptive bitrate: a delivery measured");
        // Paced: the player waited because its reserve is full (`Player`), or the
        // player paused since the last request and this one came a segment late, which measures the pause, not the link.
        let late = interval > prev_seg && paused_since;
        if full || late {
            // A paced request's sample is a lower bound only (its receive time is overstated by the wait): it is no capacity.
            self.lower = Some((bps, now));
            return None;
        }
        self.recent.push_back((bps, prev_seg, now, p.bytes as f64, receive));
        self.timed.push_back((p.bytes as f64, receive, now));
        while self.timed.len() > FIT_KEPT {
            self.timed.pop_front();
        }
        let mut media: f64 = self.recent.iter().map(|(_, s, ..)| s).sum();
        while media - self.recent.front().map_or(0.0, |(_, s, ..)| *s) >= REAL_SECONDS {
            let (_, s, ..) = self.recent.pop_front().unwrap_or((0.0, 0.0, now, 0.0, 0.0));
            media -= s;
        }
        self.last_real = Some(now);
        self.real_samples += 1;
        Some(bps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device_with(samples: &[(f64, f64, f64)], now: Instant) -> Link {
        let mut d = Link::new();
        for &(bytes, receive, seconds) in samples {
            d.recent.push_back((bytes * 8.0 / receive, seconds, now, bytes, receive));
            d.timed.push_back((bytes, receive, now));
        }
        d
    }

    #[test]
    fn the_latency_fit_finds_the_link_under_small_segments() {
        // 15 Mbit/s behind a 0.25 s round trip: the per-segment means read 2 to 7 Mbit/s, the fit the link.
        let now = Instant::now();
        let sizes = [56_000.0, 90_000.0, 130_000.0, 300_000.0, 420_000.0, 736_000.0];
        let samples: Vec<_> = sizes.iter().map(|&b| (b, 0.25 + b * 8.0 / 15e6, 3.0)).collect();
        let link = device_with(&samples, now).measured_recent(now).unwrap();
        assert!((link - 15e6).abs() < 0.2e6, "fit: {link}");
        // Sizes too alike: no fit, the mean.
        let alike: Vec<_> = [400_000.0, 410_000.0, 420_000.0, 430_000.0].iter().map(|&b| (b, 0.25 + b * 8.0 / 15e6, 3.0)).collect();
        assert!(device_with(&alike, now).measured_recent(now).unwrap() < 10e6);
    }

    #[test]
    fn the_reserve_moves_on_while_playing_and_not_while_paused() {
        assert_eq!(reserve(10.0, 4.0, 2.0, false), 4.0);
        assert_eq!(reserve(10.0, 4.0, 2.0, true), 6.0);
    }

}
