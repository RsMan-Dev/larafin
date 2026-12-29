//! Software transcodes that fall behind real time: the progress output of the run that encodes a stream says how fast it
//! goes, and a run below real time is stopped for a lighter level, which the next request starts with.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use laravel::cache;
use laravel::prelude::*;
use laravel::str::Uuid;

use crate::hls::Plan;

/// The speed a level must reach before the header: a margin for the load that rises while the stream plays.
pub(crate) const MARGIN: f64 = 1.3;

/// Wall seconds the speed during playback is measured over.
pub(crate) const WINDOW: f64 = 3.0;

/// Wall seconds the speed before the header is measured over, at least: the first progress values come after ~500 ms.
pub(crate) const SAMPLE: f64 = 0.3;

/// Level 1 scales fast, 2 skips the loop filter, 3 to 5 cap the height at 1080, 720 and 480; never enlarged.
pub(crate) fn apply(plan: &mut Plan, level: u8) {
    plan.video.fast_scale = level >= 1;
    plan.video.skip_loop_filter = level >= 2;
    let cap = match level {
        3 => 1080,
        4 => 720,
        5.. => 480,
        _ => return,
    };
    if plan.height.is_some_and(|h| h <= cap) {
        return;
    }
    // shortcut: with no height asked, the width stays; the scaler's aspect ratio fits it under the cap.
    if let (Some(width), Some(height)) = (plan.width, plan.height) {
        plan.width = Some(((width * cap) as f64 / height as f64 / 2.0).round() as i64 * 2);
    }
    plan.height = Some(cap);
}

/// Applies the level the cache holds for the stream's plan, if any; a copy or a hardware encoder has no level.
pub(crate) async fn fit(item_id: Uuid, plan_key: &str, plan: &mut Plan) -> laravel::Result<()> {
    if plan.copy_video || plan.video.hardware() {
        return Ok(());
    }
    let memory = cache::store("memory")?;
    if let Some(level) = memory.get::<u8>(&format!("hls-speed:{item_id}:{plan_key}")).await? {
        apply(plan, level);
    }
    Ok(())
}

/// The stream a run encodes, to lighten it when it is below real time.
#[derive(Clone)]
pub(crate) struct Climb {
    pub item: Uuid,
    /// The plan as chosen, before `fit`: the cache key of its level.
    pub plan_key: String,
    pub fmp4: bool,
}

/// Lightens the stream one level when its run is `speed` times real time or less, and keeps the level in the cache;
/// true when it did.
pub(crate) async fn degrade(climb: &Climb, speed: f64, after_header: bool) -> laravel::Result<bool> {
    let memory = cache::store("memory")?;
    let key = format!("hls-speed:{}:{}", climb.item, climb.plan_key);
    let level = memory.get::<u8>(&key).await?.unwrap_or(0);
    let Some(next) = next_level(level, speed, after_header, climb.fmp4) else {
        return Ok(false);
    };
    memory.put(&key, next, 10.minutes()).await?;
    tracing::warn!(speed, level = next, "below real time");
    tracing::info!(level = next, "heavy stream degraded");
    Ok(true)
}

/// The level one above `level` when the speed is too low: below MARGIN before the header, below 1.0 after it, and never
/// past 2 in fMP4 once the header is out, since it fixes the resolution.
pub(crate) fn next_level(level: u8, speed: f64, after_header: bool, fmp4: bool) -> Option<u8> {
    let (cap, threshold) = match (after_header, fmp4) {
        (true, true) => (2, 1.0),
        (true, false) => (5, 1.0),
        (false, _) => (5, MARGIN),
    };
    (level < cap && speed < threshold).then_some(level + 1)
}

/// The media time of the last `out_time_us=` line of progress `text`, in seconds; `N/A` (no output yet) gives None.
pub(crate) fn out_time(text: &str) -> Option<f64> {
    let value = text.lines().rev().find_map(|line| line.strip_prefix("out_time_us="))?;
    value.trim().parse::<i64>().ok().map(|us| us as f64 / 1_000_000.0)
}

/// The progress of a run read from its output: media time against the wall time its clock ran, paused time left out.
pub(crate) struct Rate {
    start: Instant,
    paused: Duration,
    paused_at: Option<Instant>,
    /// The end of the output not yet read as a whole line.
    line: String,
    /// The first media time read: (clock, media).
    first: Option<(f64, f64)>,
    /// Recent media times read: (clock, media), the one before the window kept as its base.
    samples: VecDeque<(f64, f64)>,
}

impl Rate {
    pub fn new(start: Instant) -> Self {
        Self {
            start,
            paused: Duration::ZERO,
            paused_at: None,
            line: String::new(),
            first: None,
            samples: VecDeque::new(),
        }
    }

    /// Wall seconds the run has been going, pauses left out.
    fn clock(&self, at: Instant) -> f64 {
        let paused = self.paused + self.paused_at.map_or(Duration::ZERO, |since| at.saturating_duration_since(since));
        at.saturating_duration_since(self.start).saturating_sub(paused).as_secs_f64()
    }

    /// Notes the run paused or resumed at `at`.
    pub fn pause(&mut self, at: Instant, paused: bool) {
        match (paused, self.paused_at) {
            (true, None) => self.paused_at = Some(at),
            (false, Some(since)) => {
                self.paused += at.saturating_duration_since(since);
                self.paused_at = None;
            }
            _ => {}
        }
    }

    /// Reads a chunk of progress output received at `at`; a line cut by the chunk waits for the next one.
    pub fn feed(&mut self, at: Instant, text: &str) {
        self.line.push_str(text);
        let Some(end) = self.line.rfind('\n') else {
            return;
        };
        let block: String = self.line.drain(..=end).collect();
        let Some(media) = out_time(&block) else {
            return;
        };
        let clock = self.clock(at);
        self.first.get_or_insert((clock, media));
        self.samples.push_back((clock, media));
        // Keeps the newest sample at or before the window's start: the base of the speed over it.
        while self.samples.len() > 1 && self.samples[1].0 <= clock - WINDOW {
            self.samples.pop_front();
        }
    }

    /// The speed of the run: over the last `WINDOW` seconds once the header is out, else since the first media time
    /// read, once `SAMPLE` seconds passed. None while there is too little to measure.
    pub fn speed(&self, after_header: bool) -> Option<f64> {
        let &(clock, media) = self.samples.back()?;
        let (from_clock, from_media) = if after_header {
            self.samples.front().copied().filter(|&(c, _)| c <= clock - WINDOW)?
        } else {
            self.first.filter(|&(c, _)| clock - c >= SAMPLE)?
        };
        let elapsed = clock - from_clock;
        (elapsed > 0.0).then_some((media - from_media) / elapsed)
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Rate, next_level, out_time};

    #[test]
    fn out_time_reads_the_last_media_time_of_a_block() {
        assert_eq!(out_time("out_time_us=1500000\n"), Some(1.5));
        assert_eq!(out_time("frame=3\nout_time_us=500000\nprogress=continue\n"), Some(0.5));
        assert_eq!(out_time("out_time_us=0\nprogress=continue\nout_time_us=3000000\nprogress=end\n"), Some(3.0));
        assert_eq!(out_time("out_time_us=N/A\nprogress=continue\n"), None);
        assert_eq!(out_time("frame=3\nprogress=continue\n"), None);
    }

    #[test]
    fn speed_leaves_the_pauses_out() {
        let t0 = Instant::now();
        let s = Duration::from_secs;
        let mut rate = Rate::new(t0);
        rate.feed(t0 + s(0) + Duration::from_millis(500), "out_time_us=0\n");
        rate.pause(t0 + s(1), true);
        rate.pause(t0 + s(3), false);
        // Two paused seconds leave 1 wall second for 2 media seconds, not 3 seconds.
        rate.feed(t0 + s(3) + Duration::from_millis(500), "out_time_us=2000000\n");
        assert!((rate.speed(false).unwrap() - 2.0).abs() < 1e-9);
    }

    #[test]
    fn speed_after_the_header_is_over_the_last_window() {
        let t0 = Instant::now();
        let mut rate = Rate::new(t0);
        for (second, media) in [(0, 0), (1, 1_000_000), (2, 2_000_000), (3, 2_500_000), (4, 3_000_000), (5, 3_500_000)] {
            rate.feed(t0 + Duration::from_secs(second), &format!("out_time_us={media}\n"));
        }
        assert!((rate.speed(true).unwrap() - 0.5).abs() < 1e-9);
        assert!((rate.speed(false).unwrap() - 0.7).abs() < 1e-9);
    }

    #[test]
    fn a_line_cut_by_a_chunk_is_read_whole() {
        let t0 = Instant::now();
        let mut rate = Rate::new(t0);
        rate.feed(t0, "out_time_us=");
        rate.feed(t0 + Duration::from_secs(1), "1000000\n");
        rate.feed(t0 + Duration::from_secs(2), "out_time_us=3000000\n");
        assert!((rate.speed(false).unwrap() - 2.0).abs() < 1e-9);
    }

    #[test]
    fn levels_climb_when_too_slow_and_stop_at_the_cap() {
        // Before the header: below the margin climbs.
        assert_eq!(next_level(0, 0.9, false, false), Some(1));
        assert_eq!(next_level(0, 1.2, false, false), Some(1));
        assert_eq!(next_level(0, 1.4, false, false), None);
        // After the header: below 1.0 climbs.
        assert_eq!(next_level(0, 0.9, true, false), Some(1));
        assert_eq!(next_level(0, 1.2, true, false), None);
        // fMP4 after the header stops at 2.
        assert_eq!(next_level(1, 0.5, true, true), Some(2));
        assert_eq!(next_level(2, 0.5, true, true), None);
        // Level 5 climbs no more.
        assert_eq!(next_level(5, 0.1, true, false), None);
        assert_eq!(next_level(5, 0.1, false, false), None);
    }
}
