//! What a playback keeps and the calendar arithmetic of its keys and statistics. Pure.

use std::collections::BTreeMap;
use std::hash::{BuildHasher, Hasher, RandomState};

use serde::{Deserialize, Serialize};

/// Without a signal for this long, an open playback is closed as if it had stopped at its last signal.
pub const STALE_SECS: u64 = 7_200;

/// A playback under way, kept under `open:<user>:<item>` from its start to its stop.
#[derive(Clone, Serialize, Deserialize)]
pub struct Open {
    pub user: String,
    pub item: String,
    pub position: i64,
    pub started_at: u64,
    pub client: String,
    pub device: String,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub seen_at: u64,
    #[serde(default)]
    pub last_position: u64,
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
    #[serde(default)]
    pub method: String,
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

/// The Unix time of 00:00 UTC on a `yyyy-mm-dd` date, the inverse of `date`.
pub fn day_start(date: &str) -> Option<u64> {
    let mut parts = date.splitn(3, '-').map(str::parse::<u64>);
    let (year, month, day) = (parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?);
    let year = year - u64::from(month <= 2);
    let (era, yoe) = (year / 400, year % 400);
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe).checked_sub(719_468).map(|days| days * 86_400)
}

pub fn hour(secs: u64) -> u64 {
    secs % 86_400 / 3_600
}

const TICKS: u64 = 10_000_000;

/// The time watched between two positions (100 ns ticks), never negative nor longer than the item (`RunTimeTicks`); no duration, no cap.
pub fn seconds(start: i64, stop: u64, runtime_ticks: Option<i64>) -> u64 {
    let watched = stop.saturating_sub(start.max(0) as u64) / TICKS;
    let duration = runtime_ticks.filter(|&t| t > 0).map(|t| t as u64 / TICKS).filter(|&d| d > 0);
    duration.map_or(watched, |d| watched.min(d))
}

/// What a stop counts: from the start position of its `open:` record, or from the beginning when that record is gone.
pub fn watched(open: Option<&Open>, stop: u64, runtime_ticks: Option<i64>) -> u64 {
    seconds(open.map_or(0, |o| o.position), stop, runtime_ticks)
}

/// Whether an open playback has had no signal (start or progress) for `STALE_SECS` at `now`.
pub fn stale(open: &Open, now: u64) -> bool {
    open.seen_at.max(open.started_at) + STALE_SECS < now
}

/// Where a stale playback ends: its last position, never before its start.
pub fn last_signal(open: &Open) -> u64 {
    open.last_position.max(open.position.max(0) as u64)
}

/// What a group of plays watched in a day: plays and seconds, with the name the summary shows.
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Group {
    pub name: String,
    pub series: Option<String>,
    pub kind: String,
    pub plays: u64,
    pub seconds: u64,
}

impl Group {
    fn count(&mut self, seconds: u64) {
        self.plays += 1;
        self.seconds += seconds;
    }

    pub fn merge(&mut self, other: &Group) {
        self.plays += other.plays;
        self.seconds += other.seconds;
    }
}

/// The counters of one UTC day, kept under `day:<yyyy-mm-dd>`, by user, item, kind, client and UTC hour.
#[derive(Serialize, Deserialize, Default)]
pub struct Day {
    pub total: Group,
    pub users: BTreeMap<String, Group>,
    pub items: BTreeMap<String, Group>,
    pub kinds: BTreeMap<String, Group>,
    pub clients: BTreeMap<String, Group>,
    pub hours: BTreeMap<u64, Group>,
}

impl Day {
    pub fn add(&mut self, p: &Play) {
        self.total.count(p.seconds);
        let user = Group { name: p.user_name.clone(), ..Group::default() };
        let item = Group { name: p.name.clone(), series: p.series.clone(), kind: p.kind.clone(), ..Group::default() };
        group(&mut self.users, &p.user, user).count(p.seconds);
        group(&mut self.items, &p.item, item).count(p.seconds);
        self.kinds.entry(p.kind.clone()).or_default().count(p.seconds);
        self.clients.entry(p.client.clone()).or_default().count(p.seconds);
        self.hours.entry(hour(p.started_at)).or_default().count(p.seconds);
    }

    pub fn merge(&mut self, other: &Day) {
        self.total.merge(&other.total);
        merge_groups(&mut self.users, &other.users);
        merge_groups(&mut self.items, &other.items);
        merge_groups(&mut self.kinds, &other.kinds);
        merge_groups(&mut self.clients, &other.clients);
        merge_groups(&mut self.hours, &other.hours);
    }
}

fn group<'a>(map: &'a mut BTreeMap<String, Group>, key: &str, new: Group) -> &'a mut Group {
    map.entry(key.to_owned()).or_insert(new)
}

fn merge_groups<K: Ord + Clone>(into: &mut BTreeMap<K, Group>, from: &BTreeMap<K, Group>) {
    for (key, g) in from {
        match into.get_mut(key) {
            Some(t) => t.merge(g),
            None => {
                into.insert(key.clone(), g.clone());
            }
        }
    }
}

/// The days of some plays, keyed by `yyyy-mm-dd`.
pub fn by_day(plays: &[Play]) -> BTreeMap<String, Day> {
    let mut days: BTreeMap<String, Day> = BTreeMap::new();
    for p in plays {
        days.entry(date(p.started_at)).or_default().add(p);
    }
    days
}

/// The `play:` keys dated before `cutoff` (`yyyy-mm-dd`), of plays or of days.
pub fn expired(keys: &[String], cutoff: &str) -> Vec<String> {
    keys.iter().filter(|k| k.split(':').nth(1).is_some_and(|d| d < cutoff)).cloned().collect()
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
        assert_eq!(day_start("1970-01-01"), Some(0));
        assert_eq!(day_start("2000-03-01"), Some(11_017 * 86_400));
        assert_eq!(day_start("2024-02-29"), Some(DAY_2024_02_29));
        assert_eq!(day_start("1969-12-31"), None);
        assert_eq!(hour(DAY_2024_02_29 + 5 * 3_600 + 10), 5);
    }

    #[test]
    fn seconds_are_the_stop_less_the_start_capped_by_the_duration() {
        assert_eq!(seconds(10 * 10_000_000, 70 * 10_000_000, Some(100 * 10_000_000)), 60);
        assert_eq!(seconds(0, 500 * 10_000_000, Some(120 * 10_000_000)), 120);
        assert_eq!(seconds(90 * 10_000_000, 10 * 10_000_000, None), 0);
        assert_eq!(seconds(0, 100 * 10_000_000, Some(0)), 100);
    }

    #[test]
    fn a_stop_without_its_open_record_counts_from_zero() {
        let open = Open { user: "u".into(), item: "i".into(), position: 30 * 10_000_000, started_at: 0, client: String::new(), device: String::new(), method: String::new(), seen_at: 0, last_position: 0 };
        assert_eq!(watched(Some(&open), 100 * 10_000_000, None), 70);
        assert_eq!(watched(None, 100 * 10_000_000, Some(60 * 10_000_000)), 60);
    }

    #[test]
    fn an_open_without_stop_closes_at_its_last_signal() {
        let open = Open { user: "u".into(), item: "i".into(), position: 0, started_at: 0, client: String::new(), device: String::new(), method: String::new(), seen_at: 60, last_position: 60 * 10_000_000 };
        assert!(stale(&open, 3 * 3_600));
        assert!(!stale(&open, 2 * 3_600));
        assert_eq!(watched(Some(&open), last_signal(&open), None), 60);
    }

    #[test]
    fn a_play_without_method_deserializes() {
        let old = r#"{"user":"u","user_name":"n","item":"i","name":"x","kind":"Movie","series":null,"started_at":0,"seconds":60,"client":"c","device":"d"}"#;
        let play: Play = serde_json::from_str(old).unwrap();
        assert_eq!((play.seconds, play.method.as_str()), (60, ""));
    }

    #[test]
    fn purge_keeps_the_recent_plays() {
        let keys: Vec<String> = ["play:2024-01-01:a", "play:2024-03-01:b", "play:2024-02-29:c"].map(String::from).to_vec();
        assert_eq!(expired(&keys, "2024-03-01"), vec!["play:2024-01-01:a", "play:2024-02-29:c"]);
        assert_eq!(key(DAY_2024_02_29, "z"), "play:2024-02-29:z");
    }
}
