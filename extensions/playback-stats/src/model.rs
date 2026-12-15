//! What a playback keeps and the calendar arithmetic of its keys and statistics. Pure.

use std::hash::{BuildHasher, Hasher, RandomState};

use serde::{Deserialize, Serialize};

/// A playback under way, kept under `open:<user>:<item>` from its start to its stop.
#[derive(Serialize, Deserialize)]
pub struct Open {
    pub user: String,
    pub item: String,
    pub position: i64,
    pub started_at: u64,
    pub client: String,
    pub device: String,
}

/// A finished playback, kept under `play:<yyyy-mm-dd>:<id>`.
#[derive(Serialize, Deserialize)]
pub struct Play {
    pub user: String,
    pub user_name: String,
    pub item: String,
    pub name: String,
    pub kind: String,
    pub series: Option<String>,
    pub started_at: u64,
    pub seconds: u64,
    pub client: String,
    pub device: String,
}

/// The key of a play, dated by the day it started (UTC).
pub fn key(started_at: u64, id: &str) -> String {
    format!("play:{}:{id}", date(started_at))
}

pub fn new_id() -> String {
    format!("{:016x}", RandomState::new().build_hasher().finish())
}

/// `yyyy-mm-dd` of a Unix time, in UTC.
pub fn date(secs: u64) -> String {
    let z = secs / 86_400 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Monday is 0.
pub fn weekday(secs: u64) -> u64 {
    (secs / 86_400 + 3) % 7
}

pub fn hour(secs: u64) -> u64 {
    secs % 86_400 / 3_600
}

/// The real time watched, never more than the item lasts (`RunTimeTicks`, in 100 ns); no duration, no cap.
pub fn seconds(elapsed: u64, runtime_ticks: Option<i64>) -> u64 {
    match runtime_ticks.map(|t| (t / 10_000_000) as u64).filter(|&d| d > 0) {
        Some(duration) => elapsed.min(duration),
        None => elapsed,
    }
}

/// The `play:` keys dated before `cutoff` (`yyyy-mm-dd`).
pub fn expired(keys: &[String], cutoff: &str) -> Vec<String> {
    keys.iter().filter(|k| k.starts_with("play:") && k.split(':').nth(1).is_some_and(|d| d < cutoff)).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY_2024_02_29: u64 = 19_782 * 86_400;

    #[test]
    fn dates_and_weekdays() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(11_017 * 86_400), "2000-03-01");
        assert_eq!(date(DAY_2024_02_29 + 86_399), "2024-02-29");
        assert_eq!(weekday(0), 3);
        assert_eq!(weekday(DAY_2024_02_29), 3);
        assert_eq!(hour(DAY_2024_02_29 + 5 * 3_600 + 10), 5);
    }

    #[test]
    fn seconds_are_capped_by_the_duration() {
        assert_eq!(seconds(100, Some(60 * 10_000_000)), 60);
        assert_eq!(seconds(100, Some(0)), 100);
        assert_eq!(seconds(100, None), 100);
    }

    #[test]
    fn purge_keeps_the_recent_plays() {
        let keys: Vec<String> = ["play:2024-01-01:a", "play:2024-03-01:b", "play:2024-02-29:c"].map(String::from).to_vec();
        assert_eq!(expired(&keys, "2024-03-01"), vec!["play:2024-01-01:a", "play:2024-02-29:c"]);
        assert_eq!(key(DAY_2024_02_29, "z"), "play:2024-02-29:z");
    }
}
