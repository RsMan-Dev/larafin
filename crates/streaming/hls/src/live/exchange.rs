use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::io::AsyncWriteExt;

use super::run::{Run, Sent, Speed};
use super::setting::Setting;
use super::timing::ANSWER;

impl Run {
    /// Asks for `setting` from segment `n` on, and waits for the segment it really starts at. False when it was refused.
    pub(crate) async fn change(&self, n: i64, setting: &Setting, dir: &str) -> bool {
        let line = {
            let mut state = self.state.lock().unwrap();
            let last = state.sent.back().map(|s| s.setting.clone()).or_else(|| state.timeline.last().map(|t| t.2.clone()));
            let Some(last) = last.filter(|last| last != setting) else { return state.ended.is_none() };
            let (line, answers) = setting.command(&last, n);
            state.sent.push_back(Sent { dir: dir.to_owned(), setting: setting.clone(), answers, from: n });
            line + "\n"
        };
        // A paused encoder answers nothing.
        self.pause(false);
        if self.stdin.lock().await.write_all(line.as_bytes()).await.is_err() {
            return false;
        }
        let since = Instant::now();
        while since.elapsed() < ANSWER {
            let (ended, answered) = {
                let state = self.state.lock().unwrap();
                (state.ended.is_some(), state.sent.is_empty())
            };
            if ended || answered {
                return !ended;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        false
    }

    /// An answer line of the encoder: the segment a command applies from, or why it does not.
    pub(crate) fn answer(&self, line: &str) {
        let Ok(value) = serde_json::from_str::<Value>(line) else { return };
        if let Some(at) = value["at"].as_f64() {
            let (now, mut speed) = (Instant::now(), self.speed.lock().unwrap());
            let (since, from) = speed.as_ref().map_or((now, at), |speed| (speed.since, speed.from));
            *speed = Some(Speed { since, from, seen: now, at });
            return;
        }
        let Some(ok) = value["ok"].as_bool() else { return };
        let mut state = self.state.lock().unwrap();
        let state = &mut *state;
        let Some(sent) = state.sent.front_mut() else { return };
        if !ok {
            state.ended.get_or_insert(format!("command refused: {}", value["error"]));
            return;
        }
        sent.from = sent.from.max(value["applies_from"].as_i64().unwrap_or(sent.from));
        sent.answers -= 1;
        if sent.answers == 0
            && let Some(done) = state.sent.pop_front()
        {
            // A later command for the same segment replaces the earlier one.
            state.timeline.retain(|(from, ..)| *from < done.from);
            state.timeline.push((done.from, done.dir, done.setting));
        }
    }
}
