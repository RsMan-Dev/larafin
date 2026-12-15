//! The administrators' figures, aggregated from the plays of a period, and the latest plays. Pure.

use std::collections::BTreeMap;

use larafin_sdk::serde_json::{Value, json};

use crate::model::{self, Play};

const TOP: usize = 10;
const HISTORY: usize = 500;

#[derive(Default)]
struct Tally {
    plays: u64,
    seconds: u64,
}

fn hours(seconds: u64) -> f64 {
    (seconds as f64 / 36.0).round() / 100.0
}

fn tally<K: Ord>(plays: &[Play], key: impl Fn(&Play) -> K) -> BTreeMap<K, Tally> {
    let mut map: BTreeMap<K, Tally> = BTreeMap::new();
    for play in plays {
        let t = map.entry(key(play)).or_default();
        t.plays += 1;
        t.seconds += play.seconds;
    }
    map
}

/// The groups by time watched, the most first.
fn ranked<K: Ord>(plays: &[Play], key: impl Fn(&Play) -> K) -> Vec<(K, Tally)> {
    let mut groups: Vec<_> = tally(plays, key).into_iter().collect();
    groups.sort_by(|a, b| b.1.seconds.cmp(&a.1.seconds));
    groups
}

/// A bucket of a fixed scale (hour, weekday), zero when nothing played in it.
fn bucket(map: &BTreeMap<u64, Tally>, at: u64) -> (f64, u64) {
    map.get(&at).map_or((0.0, 0), |t| (hours(t.seconds), t.plays))
}

pub fn summary(plays: &[Play]) -> Value {
    let by_user = ranked(plays, |p| (p.user.clone(), p.user_name.clone()));
    let by_item = ranked(plays, |p| (p.item.clone(), p.series.clone(), p.name.clone(), p.kind.clone()));
    let by_day = tally(plays, |p| model::date(p.started_at));
    let by_hour = tally(plays, |p| model::hour(p.started_at));
    let by_weekday = tally(plays, |p| model::weekday(p.started_at));
    let by_kind = ranked(plays, |p| p.kind.clone());
    let by_client = ranked(plays, |p| p.client.clone());
    let seconds: u64 = plays.iter().map(|p| p.seconds).sum();
    json!({
        "total": { "hours": hours(seconds), "plays": plays.len() },
        "users": by_user.iter().map(|((id, name), t)| json!({ "id": id, "name": name, "hours": hours(t.seconds), "plays": t.plays })).collect::<Vec<_>>(),
        "items": by_item.iter().take(TOP).map(|((id, series, name, kind), t)| json!({ "id": id, "series": series, "name": name, "kind": kind, "hours": hours(t.seconds), "plays": t.plays })).collect::<Vec<_>>(),
        "days": by_day.iter().map(|(date, t)| json!({ "date": date, "hours": hours(t.seconds), "plays": t.plays })).collect::<Vec<_>>(),
        "hours": (0..24).map(|h| { let (hours, plays) = bucket(&by_hour, h); json!({ "hour": h, "hours": hours, "plays": plays }) }).collect::<Vec<_>>(),
        "weekdays": (0..7).map(|d| { let (hours, plays) = bucket(&by_weekday, d); json!({ "weekday": d, "hours": hours, "plays": plays }) }).collect::<Vec<_>>(),
        "kinds": by_kind.iter().map(|(kind, t)| json!({ "kind": kind, "hours": hours(t.seconds), "plays": t.plays })).collect::<Vec<_>>(),
        "clients": by_client.iter().map(|(client, t)| json!({ "client": client, "hours": hours(t.seconds), "plays": t.plays })).collect::<Vec<_>>(),
    })
}

/// The latest plays, of one user when `user` is set, at most 500.
pub fn history(mut plays: Vec<Play>, user: Option<&str>) -> Vec<Play> {
    plays.retain(|p| user.is_none_or(|u| p.user == u));
    plays.sort_by(|a, b| b.started_at.cmp(&a.started_at));
    plays.truncate(HISTORY);
    plays
}

#[cfg(test)]
mod tests {
    use super::*;

    fn play(user: &str, kind: &str, started_at: u64, seconds: u64) -> Play {
        Play {
            user: user.into(),
            user_name: user.to_uppercase(),
            item: format!("{kind}{started_at}"),
            name: "x".into(),
            kind: kind.into(),
            series: None,
            started_at,
            seconds,
            client: "web".into(),
            device: "pc".into(),
        }
    }

    #[test]
    fn summary_adds_up_by_user_kind_and_hour() {
        let plays = [play("a", "Movie", 3_600 * 5, 3_600), play("a", "Episode", 3_600 * 5 + 60, 1_800), play("b", "Movie", 0, 360)];
        let s = summary(&plays);
        assert_eq!(s["total"], json!({ "hours": 1.6, "plays": 3 }));
        assert_eq!(s["users"][0], json!({ "id": "a", "name": "A", "hours": 1.5, "plays": 2 }));
        assert_eq!(s["kinds"][0]["kind"], "Movie");
        assert_eq!(s["hours"][5], json!({ "hour": 5, "hours": 1.5, "plays": 2 }));
        assert_eq!(s["hours"][0]["plays"], 1);
        assert_eq!(s["weekdays"].as_array().map(Vec::len), Some(7));
    }

    #[test]
    fn history_is_the_latest_of_one_user() {
        let plays = vec![play("a", "Movie", 1, 1), play("b", "Movie", 3, 1), play("a", "Movie", 2, 1)];
        let kept = history(plays, Some("a"));
        assert_eq!(kept.iter().map(|p| p.started_at).collect::<Vec<_>>(), vec![2, 1]);
    }
}
