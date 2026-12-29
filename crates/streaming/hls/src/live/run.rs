use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::atomic::{AtomicBool, AtomicI64};
use std::time::{Duration, Instant};

use laravel::str::Uuid;
use rustix::process::{Pid, Signal, kill_process};
use tokio::process::ChildStdin;

use super::setting::Setting;
use super::spec::Spec;
use super::timing::AHEAD;
use crate::job::Owner;

/// A command sent and not answered yet.
pub(crate) struct Sent {
    pub(crate) dir: String,
    pub(crate) setting: Setting,
    pub(crate) answers: usize,
    pub(crate) from: i64,
}

#[derive(Default)]
pub(crate) struct State {
    /// The settings in effect, each from its segment on, with the cache folder of its segments.
    pub(crate) timeline: Vec<(i64, String, Setting)>,
    pub(crate) sent: VecDeque<Sent>,
    /// Set once the process ended or refused a command: why.
    pub(crate) ended: Option<String>,
}

pub(crate) struct Run {
    pub(crate) stable: String,
    pub(crate) owner: Owner,
    pub(crate) item: Uuid,
    pub(crate) start: i64,
    pub(crate) length: f64,
    pub(crate) dir: PathBuf,
    pub(crate) ext: &'static str,
    pub(crate) pid: Option<Pid>,
    pub(crate) stdin: tokio::sync::Mutex<ChildStdin>,
    pub(crate) state: Mutex<State>,
    pub(crate) written: AtomicI64,
    pub(crate) asked: AtomicI64,
    pub(crate) touched: Mutex<Instant>,
    pub(crate) paused: AtomicBool,
    pub(crate) speed: Mutex<Option<Speed>>,
    pub(crate) began: Instant,
    /// How long its first segment took.
    pub(crate) opened: OnceLock<Duration>,
}

/// The film's time the encoder reached, `at` when last `seen`, and where it was as the measure began: its speed, from its first
/// pictures on, the opening of the film left out.
pub(crate) struct Speed {
    pub(crate) since: Instant,
    pub(crate) from: f64,
    pub(crate) seen: Instant,
    pub(crate) at: f64,
}

impl Run {
    /// The last whole segment: the encoder names one once it is whole.
    pub(crate) fn written(&self) -> i64 {
        let mut n = self.written.load(Relaxed);
        while self.file(n + 1).exists() {
            n += 1;
        }
        self.written.store(n, Relaxed);
        n
    }

    pub(crate) fn file(&self, n: i64) -> PathBuf {
        self.dir.join(format!("{n}.{}", self.ext))
    }

    fn signal(&self, signal: Signal) {
        if let Some(pid) = self.pid.filter(|_| self.state.lock().unwrap().ended.is_none()) {
            let _ = kill_process(pid, signal);
        }
    }

    pub(crate) fn pause(&self, paused: bool) {
        if self.paused.swap(paused, Relaxed) != paused {
            self.signal(if paused { Signal::STOP } else { Signal::CONT });
        }
    }

    /// Runs while less than `AHEAD` is made past segment `n`, or a command waits for its answer; paused otherwise. Woken at
    /// each request, a light picture gained more film than the player played: minutes of an old rate stood before the next.
    pub(crate) fn pace(&self, n: i64) {
        let ahead = (self.written() - n) as f64 * self.length;
        let answering = !self.state.lock().unwrap().sent.is_empty();
        self.pause(!answering && ahead >= AHEAD.max(2.0 * self.length));
    }

    pub(crate) fn end(&self, why: &str) {
        self.signal(Signal::KILL);
        self.state.lock().unwrap().ended.get_or_insert(why.to_owned());
    }

    /// The setting segment `n` has, once every command sent is answered.
    pub(crate) fn at(&self, n: i64) -> Option<(String, Setting)> {
        let state = self.state.lock().unwrap();
        state.timeline.iter().rev().find(|(from, ..)| *from <= n).map(|(_, dir, setting)| (dir.clone(), setting.clone()))
    }

    /// Whether segment `n`, made or begun heavier than asked now, is served as it is: the reserve pays for it, or a new run
    /// would bring its lighter one later. A new run takes at least the time this one took to its first segment, by the pixels to
    /// make: a 4K start is no measure of a 720p one.
    pub(crate) async fn worth_serving(&self, n: i64, spec: &Spec) -> bool {
        let bits = match (tokio::fs::metadata(self.file(n)).await, self.at(n)) {
            (Ok(file), _) => (file.len() * 8) as f64,
            // Begun: the most its rate lets it weigh.
            (_, Some((_, setting))) => setting.total as f64 * self.length,
            _ => return false,
        };
        if spec.payable.is_some_and(|payable| bits <= payable) {
            return true;
        }
        let Some((link, opened)) = spec.link.zip(self.opened.get()) else { return false };
        let area = |(w, h): (i64, i64)| (w * h) as f64;
        let smaller = self.at(self.start).map_or(1.0, |(_, first)| (area(spec.setting.size) / area(first.size)).min(1.0));
        bits / link <= opened.as_secs_f64() * smaller + spec.setting.total as f64 * self.length / link
    }

    /// The width its picture is made too slowly at: the size of its last setting, None before any.
    pub(crate) fn slowed_width(&self) -> Option<i64> {
        self.state.lock().unwrap().timeline.last().map(|(.., setting)| setting.size.0)
    }

    pub(crate) fn ended(&self) -> Option<String> {
        self.state.lock().unwrap().ended.clone()
    }
}
