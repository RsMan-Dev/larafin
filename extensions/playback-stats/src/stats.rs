//! The administrators' figures, summed from the days of a period, and the latest plays. Pure.

use std::collections::BTreeMap;

use larafin_sdk::serde_json::{Value, json};

use crate::model::{self, Day, Group, Play};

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

pub fn summary(days: &BTreeMap<String, Day>) -> Value {
    let mut all = Day::default();
    days.values().for_each(|d| all.merge(d));
    // Each UTC hour that played, at its instant: the browser files them by its own day, hour and weekday.
    let slots = days.iter().filter_map(|(date, d)| Some((model::day_start(date)?, d))).flat_map(|(start, d)| {
        d.hours.iter().map(move |(h, g)| json!({ "at": start + h * 3_600, "seconds": g.seconds, "plays": g.plays }))
    });
    json!({
        "total": { "hours": hours(all.total.seconds), "plays": all.total.plays },
        "users": ranked(&all.users).iter().map(|(id, g)| json!({ "id": id, "name": g.name, "hours": hours(g.seconds), "plays": g.plays })).collect::<Vec<_>>(),
        "items": ranked(&all.items).iter().take(TOP).map(|(id, g)| json!({ "id": id, "series": g.series, "name": g.name, "kind": g.kind, "hours": hours(g.seconds), "plays": g.plays })).collect::<Vec<_>>(),
        "slots": slots.collect::<Vec<_>>(),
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
        }
    }

    #[test]
    fn summary_adds_up_by_user_kind_and_hour() {
        let plays = [play("a", "Movie", 3_600 * 5, 3_600), play("a", "Episode", 3_600 * 5 + 60, 1_800), play("b", "Movie", 0, 360)];
        let s = summary(&model::by_day(&plays));
        assert_eq!(s["total"], json!({ "hours": 1.6, "plays": 3 }));
        assert_eq!(s["users"][0], json!({ "id": "a", "name": "A", "hours": 1.5, "plays": 2 }));
        assert_eq!(s["kinds"][0]["kind"], "Movie");
        assert_eq!(s["slots"], json!([{ "at": 0, "seconds": 360, "plays": 1 }, { "at": 18_000, "seconds": 5_400, "plays": 2 }]));
    }

    #[test]
    fn day_records_add_up_into_the_period() {
        let day = 86_400;
        let plays = [play("a", "Movie", 10, 100), play("a", "Movie", day + 10, 50), play("b", "Episode", day + 20, 25)];
        let days = model::by_day(&plays);
        assert_eq!(days.len(), 2);
        let s = summary(&days);
        assert_eq!(s["slots"][1], json!({ "at": day, "seconds": 75, "plays": 2 }));
        assert_eq!(s["total"]["plays"], 3);
        assert_eq!(s["items"].as_array().map(Vec::len), Some(3));
    }

    #[test]
    fn history_is_the_latest_of_one_user() {
        let plays = vec![play("a", "Movie", 1, 1), play("b", "Movie", 3, 1), play("a", "Movie", 2, 1)];
        let kept = history(plays, Some("a"));
        assert_eq!(kept.iter().map(|p| p.started_at).collect::<Vec<_>>(), vec![2, 1]);
    }
}
