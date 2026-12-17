//! The administrators' figures, summed from the days of a period, and the latest plays. Pure.

use std::collections::BTreeMap;

use larafin_sdk::serde_json::{Value, json};

use crate::model::{Day, Group, Play};

const TOP: usize = 10;
const HISTORY: usize = 500;

fn hours(seconds: u64) -> f64 {
    (seconds as f64 / 36.0).round() / 100.0
}

/// The groups by time watched, the most first.
fn ranked<K: Ord>(map: &BTreeMap<K, Group>) -> Vec<(&K, &Group)> {
    let mut groups: Vec<_> = map.iter().collect();
    groups.sort_by_key(|g| std::cmp::Reverse(g.1.seconds));
    groups
}

/// A bucket of a fixed scale (hour, weekday), zero when nothing played in it.
fn bucket(map: &BTreeMap<u64, Group>, at: u64) -> (f64, u64) {
    map.get(&at).map_or((0.0, 0), |g| (hours(g.seconds), g.plays))
}

pub fn summary(days: &BTreeMap<String, Day>) -> Value {
    let mut all = Day::default();
    days.values().for_each(|d| all.merge(d));
    let mut weekdays: BTreeMap<u64, Group> = BTreeMap::new();
    for d in days.values() {
        weekdays.entry(d.weekday).or_default().merge(&d.total);
    }
    json!({
        "total": { "hours": hours(all.total.seconds), "plays": all.total.plays },
        "users": ranked(&all.users).iter().map(|(id, g)| json!({ "id": id, "name": g.name, "hours": hours(g.seconds), "plays": g.plays })).collect::<Vec<_>>(),
        "items": ranked(&all.items).iter().take(TOP).map(|(id, g)| json!({ "id": id, "series": g.series, "name": g.name, "kind": g.kind, "hours": hours(g.seconds), "plays": g.plays })).collect::<Vec<_>>(),
        "days": days.iter().map(|(date, d)| json!({ "date": date, "hours": hours(d.total.seconds), "plays": d.total.plays })).collect::<Vec<_>>(),
        "hours": (0..24).map(|h| { let (hours, plays) = bucket(&all.hours, h); json!({ "hour": h, "hours": hours, "plays": plays }) }).collect::<Vec<_>>(),
        "weekdays": (0..7).map(|d| { let (hours, plays) = bucket(&weekdays, d); json!({ "weekday": d, "hours": hours, "plays": plays }) }).collect::<Vec<_>>(),
        "kinds": ranked(&all.kinds).iter().map(|(kind, g)| json!({ "kind": kind, "hours": hours(g.seconds), "plays": g.plays })).collect::<Vec<_>>(),
        "clients": ranked(&all.clients).iter().map(|(client, g)| json!({ "client": client, "hours": hours(g.seconds), "plays": g.plays })).collect::<Vec<_>>(),
    })
}

/// The latest plays, of one user when `user` is set, at most 500.
pub fn history(mut plays: Vec<Play>, user: Option<&str>) -> Vec<Play> {
    plays.retain(|p| user.is_none_or(|u| p.user == u));
    plays.sort_by_key(|p| std::cmp::Reverse(p.started_at));
    plays.truncate(HISTORY);
    plays
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model;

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
            method: String::new(),
            utc_offset: 0,
        }
    }

    #[test]
    fn plays_count_in_the_server_local_time() {
        // 23:30 UTC on 1970-01-01 is 00:30 on the 2nd at UTC+01:00.
        let at = 23 * 3_600 + 1_800;
        let days = model::by_day(&[Play { utc_offset: 3_600, ..play("a", "Movie", at, 60) }]);
        let day = &days["1970-01-02"];
        assert_eq!(day.hours.keys().copied().collect::<Vec<_>>(), [0]);
        assert_eq!(day.weekday, 4);
    }

    #[test]
    fn summary_adds_up_by_user_kind_and_hour() {
        let plays = [play("a", "Movie", 3_600 * 5, 3_600), play("a", "Episode", 3_600 * 5 + 60, 1_800), play("b", "Movie", 0, 360)];
        let s = summary(&model::by_day(&plays));
        assert_eq!(s["total"], json!({ "hours": 1.6, "plays": 3 }));
        assert_eq!(s["users"][0], json!({ "id": "a", "name": "A", "hours": 1.5, "plays": 2 }));
        assert_eq!(s["kinds"][0]["kind"], "Movie");
        assert_eq!(s["hours"][5], json!({ "hour": 5, "hours": 1.5, "plays": 2 }));
        assert_eq!(s["hours"][0]["plays"], 1);
        assert_eq!(s["weekdays"].as_array().map(Vec::len), Some(7));
    }

    #[test]
    fn day_records_add_up_into_the_period() {
        let day = 86_400;
        let plays = [play("a", "Movie", 10, 100), play("a", "Movie", day + 10, 50), play("b", "Episode", day + 20, 25)];
        let days = model::by_day(&plays);
        assert_eq!(days.len(), 2);
        let s = summary(&days);
        assert_eq!(s["days"][1], json!({ "date": "1970-01-02", "hours": 0.02, "plays": 2 }));
        assert_eq!(s["total"]["plays"], 3);
        assert_eq!(s["items"].as_array().map(Vec::len), Some(3));
        assert_eq!(s["weekdays"][3]["plays"], 1);
        assert_eq!(s["weekdays"][4]["plays"], 2);
    }

    #[test]
    fn history_is_the_latest_of_one_user() {
        let plays = vec![play("a", "Movie", 1, 1), play("b", "Movie", 3, 1), play("a", "Movie", 2, 1)];
        let kept = history(plays, Some("a"));
        assert_eq!(kept.iter().map(|p| p.started_at).collect::<Vec<_>>(), vec![2, 1]);
    }
}
