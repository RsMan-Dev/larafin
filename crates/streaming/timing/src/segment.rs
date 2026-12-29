//! Where the time of one segment request goes: `mark(step)` records the time since the previous mark, and dropping the
//! `Timing` logs one "segment timing" line when the request took longer than `SLOW_MS`. It only measures and logs.

use std::fmt::Write;
use std::time::Instant;

/// A request longer than this logs its steps. The 500 ms is a choice, not measured and not from a source: it keeps the
/// log to the requests that are slow enough to matter, and leaves out the ordinary ones.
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    use tracing::span::{Attributes, Id, Record};
    use tracing::{Event, Metadata, Subscriber};

    use super::{SLOW_MS, Timing};

    /// Notes whether it received an event, so that a drop is seen to log or not to log.
    struct Logged(Arc<AtomicBool>);

    impl Subscriber for Logged {
        fn enabled(&self, _: &Metadata<'_>) -> bool {
            true
        }

        fn new_span(&self, _: &Attributes<'_>) -> Id {
            Id::from_u64(1)
        }

        fn record(&self, _: &Id, _: &Record<'_>) {}

        fn record_follows_from(&self, _: &Id, _: &Id) {}

        fn event(&self, _: &Event<'_>) {
            self.0.store(true, Ordering::SeqCst);
        }

        fn enter(&self, _: &Id) {}

        fn exit(&self, _: &Id) {}
    }

    fn logs_when_dropped(timing: Timing) -> bool {
        let logged = Arc::new(AtomicBool::new(false));
        tracing::subscriber::with_default(Logged(logged.clone()), || drop(timing));
        logged.load(Ordering::SeqCst)
    }

    fn started_ago(millis: u64) -> Timing {
        let mut timing = Timing::start(7);
        timing.started = Instant::now() - Duration::from_millis(millis);
        timing
    }

    #[test]
    fn a_new_timing_has_no_steps_and_no_cache_answer_yet() {
        let timing = Timing::start(7);
        assert!(timing.steps.is_empty());
        assert_eq!(timing.cache_hit, None);
    }

    #[test]
    fn each_mark_records_its_step_in_order() {
        let mut timing = Timing::start(7);
        timing.mark("read");
        timing.mark("encode");
        let names: Vec<&str> = timing.steps.iter().map(|(step, _)| *step).collect();
        assert_eq!(names, ["read", "encode"]);
    }

    #[test]
    fn a_fast_request_logs_nothing_when_dropped() {
        assert!(!logs_when_dropped(started_ago(400)));
    }

    #[test]
    fn a_slow_request_logs_when_dropped() {
        assert!(logs_when_dropped(started_ago(600)));
    }

    #[test]
    fn a_request_one_millisecond_past_the_limit_logs() {
        assert!(logs_when_dropped(started_ago(SLOW_MS as u64 + 1)));
    }
}
