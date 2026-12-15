//! Keeps each playback as a line of history (who, what, on which client, how long) and answers the administrators'
//! statistics from it. Playbacks start as `open:` records and become `play:` lines and `day:` counters when they stop.

mod model;
mod stats;

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::serde_json::{self, Value};
use larafin_sdk::{Event, EventKind, Extension, LogLevel, Request, Response, host};
use model::{Day, Open, Play};
use serde::Deserialize;

#[derive(Deserialize)]
struct Settings {
    #[serde(default = "retention")]
    retention_days: u64,
}

fn retention() -> u64 {
    365
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn api(path: &str) -> Result<Value, String> {
    host::api(&Request::get(path))?.parse()
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}

/// Ids compare without dashes: the API spells them with, the events without.
fn same(id: &Value, other: &str) -> bool {
    id.as_str().is_some_and(|id| id.replace('-', "").eq_ignore_ascii_case(other))
}

/// Remembers the playback under way with its client and device, from the sessions the API lists now.
fn started(user: &str, item: &str, data: &str) -> Result<(), String> {
    let position = serde_json::from_str::<Option<i64>>(data).ok().flatten().unwrap_or(0);
    let sessions = api("/Sessions?ActiveWithinSeconds=120")?;
    let list = sessions.as_array().map(Vec::as_slice).unwrap_or_default();
    let of_user = |s: &&Value| same(&s["UserId"], user);
    let session = list.iter().filter(of_user).find(|s| same(&s["NowPlayingItem"]["Id"], item)).or_else(|| list.iter().find(of_user));
    let open = Open {
        user: user.into(),
        item: item.into(),
        position,
        started_at: now(),
        client: session.map(|s| text(s, "Client")).unwrap_or_default(),
        device: session.map(|s| text(s, "DeviceName")).unwrap_or_default(),
    };
    host::set(&format!("open:{user}:{item}"), &serde_json::to_vec(&open).map_err(|e| e.to_string())?);
    Ok(())
}

/// Writes the play that the `open:` record started, unless it lasted under 10 seconds, then forgets the record.
/// Without the record, the play counts from the start of the item.
fn stopped(user: &str, item: &str, data: &str) -> Result<(), String> {
    let key = format!("open:{user}:{item}");
    let open = host::get(&key).and_then(|b| serde_json::from_slice::<Open>(&b).ok());
    let stop = serde_json::from_str::<Option<u64>>(data).ok().flatten().unwrap_or(0);
    let found = api(&format!("/Items/{item}"))?;
    let seconds = model::watched(open.as_ref(), stop, found["RunTimeTicks"].as_i64());
    if open.is_none() {
        host::log(LogLevel::Warn, &format!("playback-stats: no open record for {key}, counted from the start"));
    }
    if seconds >= 10 {
        let (started_at, client, device) = match open {
            Some(o) => (o.started_at, o.client, o.device),
            None => (now().saturating_sub(seconds), String::new(), String::new()),
        };
        let play = Play {
            user: user.into(),
            user_name: text(&api(&format!("/Users/{user}"))?, "Name"),
            item: item.into(),
            name: text(&found, "Name"),
            kind: text(&found, "Type"),
            series: found["SeriesName"].as_str().map(String::from),
            started_at,
            seconds,
            client,
            device,
        };
        ensure_days();
        host::set(&model::key(started_at, &model::new_id()), &serde_json::to_vec(&play).map_err(|e| e.to_string())?);
        count_day(&play)?;
    }
    host::delete(&key);
    Ok(())
}

/// Adds a play to the counters of its day.
fn count_day(play: &Play) -> Result<(), String> {
    let key = format!("day:{}", model::date(play.started_at));
    // shortcut: concurrent stops on the same day may lose one increment, move to per-stop keys if it matters
    let mut day: Day = host::get(&key).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    day.add(play);
    host::set(&key, &serde_json::to_vec(&day).map_err(|e| e.to_string())?);
    Ok(())
}

/// Builds the `day:` counters from the `play:` lines when no day exists yet: once, for the plays kept before them.
fn ensure_days() {
    if !host::keys("day:").is_empty() {
        return;
    }
    let plays: Vec<Play> = host::keys("play:").iter().filter_map(|key| host::get(key)).filter_map(|b| serde_json::from_slice(&b).ok()).collect();
    for (date, day) in model::by_day(&plays) {
        host::set(&format!("day:{date}"), &serde_json::to_vec(&day).unwrap_or_default());
    }
}

/// The plays of the last `days` days, read from the keys dated from then on.
fn recent(days: u64) -> Vec<Play> {
    let since = now().saturating_sub(days * 86_400);
    let from = format!("play:{}", model::date(since));
    host::keys("play:")
        .into_iter()
        .filter(|key| *key >= from)
        .filter_map(|key| host::get(&key))
        .filter_map(|b| serde_json::from_slice::<Play>(&b).ok())
        .filter(|p| p.started_at >= since)
        .collect()
}

/// The counters of the days of the last `days` days, keyed by date.
fn recent_days(days: u64) -> BTreeMap<String, Day> {
    let from = format!("day:{}", model::date(now().saturating_sub(days * 86_400)));
    host::keys("day:")
        .into_iter()
        .filter(|key| *key >= from)
        .filter_map(|key| {
            let day = host::get(&key).and_then(|b| serde_json::from_slice::<Day>(&b).ok())?;
            Some((key["day:".len()..].to_owned(), day))
        })
        .collect()
}

fn is_admin(user: &str) -> Result<bool, String> {
    Ok(api(&format!("/Users/{user}"))?["Policy"]["IsAdministrator"].as_bool() == Some(true))
}

fn purge() -> Result<(), String> {
    let days = larafin_sdk::settings::<Settings>()?.retention_days;
    if days > 0 {
        let cutoff = model::date(now().saturating_sub(days * 86_400));
        let old = model::expired(&host::keys("play:"), &cutoff);
        old.iter().for_each(|key| host::delete(key));
        model::expired(&host::keys("day:"), &cutoff).iter().for_each(|key| host::delete(key));
        host::log(LogLevel::Info, &format!("purged {} plays before {cutoff}", old.len()));
    }
    for key in host::keys("open:") {
        let stale = host::get(&key).and_then(|b| serde_json::from_slice::<Open>(&b).ok()).is_some_and(|o| o.started_at + 86_400 < now());
        if stale {
            host::delete(&key);
        }
    }
    Ok(())
}

fn period(request: &Request) -> u64 {
    request.param("days").and_then(|d| d.parse().ok()).unwrap_or(30).clamp(1, 3650)
}

struct PlaybackStats;

impl Extension for PlaybackStats {
    fn handle(request: Request) -> Response {
        let Some(user) = request.user.clone() else { return Response::text(401, "sign in") };
        match is_admin(&user) {
            Ok(true) => {}
            Ok(false) => return Response::text(403, "administrators only"),
            Err(e) => return Response::text(500, &e),
        }
        let days = period(&request);
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/summary") => {
                ensure_days();
                Response::json(&stats::summary(&recent_days(days)))
            }
            ("GET", "/history") => Response::json(&stats::history(recent(days), request.param("user").as_deref())),
            _ => Response::text(404, "not found"),
        }
    }

    fn on_event(event: Event) {
        let (Some(user), Some(item)) = (&event.user, &event.item) else { return };
        let result = match event.kind {
            EventKind::PlaybackStart => started(user, item, &event.data),
            EventKind::PlaybackStop => stopped(user, item, &event.data),
            _ => return,
        };
        if let Err(e) = result {
            host::log(LogLevel::Warn, &format!("playback-stats: {e}"));
        }
    }

    fn run_task(name: String) -> Result<(), String> {
        match name.as_str() {
            "purge" => purge(),
            _ => Err(format!("no task `{name}`")),
        }
    }
}

larafin_sdk::export!(PlaybackStats);
