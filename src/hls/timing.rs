//! Where the time of one segment request goes: `mark(step)` records the time since the previous mark, and dropping the
//! `Timing` logs one "segment timing" line when the request took longer than `SLOW_MS`. It only measures and logs.

use std::fmt::Write;
use std::time::Instant;

/// A request longer than this logs its steps.
const SLOW_MS: u128 = 500;

pub struct Timing {
    segment: i64,
    started: Instant,
    last: Instant,
    steps: Vec<(&'static str, u128)>,
    /// Whether the bytes came from the cache, once the request has asked.
    pub cache_hit: Option<bool>,
}

impl Timing {
    pub fn start(segment: i64) -> Self {
        let now = Instant::now();
        Self {
            segment,
            started: now,
            last: now,
            steps: Vec::new(),
            cache_hit: None,
        }
    }

    /// Records `step` as the time since the previous mark.
    pub fn mark(&mut self, step: &'static str) {
        let now = Instant::now();
        self.steps.push((step, now.duration_since(self.last).as_millis()));
        self.last = now;
    }
}

impl Drop for Timing {
    /// Also on an error or a cancelled request: those are the slow ones that matter.
    fn drop(&mut self) {
        let total = self.started.elapsed().as_millis();
        if total <= SLOW_MS {
            return;
        }
        let mut steps = String::new();
        for (step, ms) in &self.steps {
            if !steps.is_empty() {
                steps.push(' ');
            }
            let _ = write!(steps, "{step}={ms}");
        }
        tracing::warn!(
            segment = self.segment,
            total_ms = total as u64,
            cache_hit = ?self.cache_hit,
            steps = %steps,
            "segment timing"
        );
    }
}
