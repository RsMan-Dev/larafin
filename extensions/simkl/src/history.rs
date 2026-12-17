//! Playback as Simkl hears it: a movie or episode played to the end is marked as watched, the rest is left alone.

use larafin_sdk::{cached_json, host};
use serde_json::{Value, json};

use crate::jellyfin::{self, Item};
use crate::queue;
use crate::simkl::{self, Ids, Outcome, Settings, now};

const DAY: u32 = 24 * 3600;

/// The ids of a show, kept a day: each of its episodes asks for them.
fn show_ids(id: &str) -> Result<Ids, String> {
    cached_json(&format!("show:{id}"), DAY, || Ok(Ids::of(&jellyfin::item(id)?.provider_ids)))
}

/// The mark of an item sent for a user, kept a day: a second stop past the watched share sends nothing.
fn sent_key(user: &str, item_id: &str) -> String {
    format!("sent:{user}:{item_id}")
}

/// The claim on an item while its send is in flight, a minute at most: a stop meanwhile sends nothing.
fn busy_key(user: &str, item_id: &str) -> String {
    format!("busy:{user}:{item_id}")
}

const SENDING: u32 = 60;

/// Whether a mark goes to Simkl: not once it was sent, and not while another stop holds its claim.
fn claimed(sent: bool, claim: impl FnOnce() -> bool) -> bool {
    !sent && claim()
}

/// Share of the length, in percent, that counts as watched to the end.
const WATCHED: f64 = 80.0;

/// Whether playback stopped at `position_ticks` is past the watched share; never when the length is unknown.
pub fn watched(position_ticks: u64, runtime_ticks: u64) -> bool {
    runtime_ticks > 0 && position_ticks as f64 * 100.0 / runtime_ticks as f64 >= WATCHED
}

/// The `/sync/history` body of a movie, or of an episode with its show's ids; `None` for anything else or without ids.
pub fn body(item: &Item, show: Option<&Ids>, watched_at: &str) -> Option<Value> {
    match item.kind.as_str() {
        "Movie" => Some(json!({ "movies": [{ "ids": Ids::of(&item.provider_ids).json()?, "watched_at": watched_at }] })),
        "Episode" => {
            let ids = show?.json()?;
            let (season, number) = (item.parent_index_number?, item.index_number?);
            Some(json!({ "shows": [{ "ids": ids, "seasons": [{ "number": season, "episodes": [{ "number": number, "watched_at": watched_at }] }] }] }))
        }
        _ => None,
    }
}

/// Marks an item watched for a linked user when playback stopped past the watched share; a send Simkl cannot take now is queued.
pub fn mark(settings: &Settings, user: &str, item_id: &str, position_ticks: u64) -> Result<(), String> {
    let Some(token) = simkl::token(user) else { return Ok(()) };
    let item = jellyfin::item(item_id)?;
    if !watched(position_ticks, item.run_time_ticks) {
        return Ok(());
    }
    let show = match &item.series_id {
        Some(id) if item.kind == "Episode" => Some(show_ids(id)?),
        _ => None,
    };
    let Some(body) = body(&item, show.as_ref(), &iso(now())) else { return Ok(()) };
    let (sent, busy) = (sent_key(user, item_id), busy_key(user, item_id));
    if !claimed(host::cache_get(&sent).is_some(), || host::cache_add(&busy, "1", SENDING)) {
        return Ok(());
    }
    let outcome = simkl::send_history(settings, &token, &body);
    if matches!(outcome, Outcome::Sent) {
        host::cache_put(&sent, "1", DAY);
    }
    host::cache_forget(&busy);
    match outcome {
        Outcome::Sent => Ok(()),
        Outcome::Retry(e) => {
            queue::push(user, body);
            Err(format!("{e}, queued"))
        }
        Outcome::Refused(status) => Err(format!("Simkl HTTP {status}")),
        Outcome::Missing(titles) => Err(format!("not found on Simkl, not marked: {titles}")),
    }
}

/// `yyyy-mm-ddThh:mm:ssZ` of a Unix time, in UTC.
fn iso(secs: u64) -> String {
    let day = secs % 86_400;
    format!("{}T{:02}:{:02}:{:02}Z", ymd(secs), day / 3600, day % 3600 / 60, day % 60)
}

/// `yyyy-mm-dd` of a Unix time, in UTC.
fn ymd(secs: u64) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: &str, provider: &[(&str, &str)], season: Option<u32>, number: Option<u32>) -> Item {
        let provider_ids = provider.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        Item { kind: kind.into(), provider_ids, parent_index_number: season, index_number: number, ..Item::default() }
    }

    #[test]
    fn a_movie_is_sent_by_the_ids_it_has() {
        let movie = item("Movie", &[("Imdb", "tt0137523"), ("Tmdb", "550")], None, None);
        assert_eq!(body(&movie, None, "2026-12-15T10:00:00Z").unwrap(), json!({ "movies": [{ "ids": { "imdb": "tt0137523", "tmdb": 550 }, "watched_at": "2026-12-15T10:00:00Z" }] }));
        assert!(body(&item("Movie", &[], None, None), None, "").is_none());
    }

    #[test]
    fn an_episode_is_sent_with_its_show_ids_and_its_place() {
        let episode = item("Episode", &[], Some(2), Some(5));
        let show = Ids { tvdb: Some(81189), ..Ids::default() };
        assert_eq!(
            body(&episode, Some(&show), "t").unwrap(),
            json!({ "shows": [{ "ids": { "tvdb": 81189 }, "seasons": [{ "number": 2, "episodes": [{ "number": 5, "watched_at": "t" }] }] }] })
        );
        assert!(body(&episode, None, "").is_none());
        assert!(body(&item("Episode", &[], None, Some(5)), Some(&show), "").is_none());
    }

    #[test]
    fn a_title_is_watched_from_eighty_percent() {
        assert!(watched(80, 100));
        assert!(!watched(79, 100));
        assert!(!watched(1, 0));
    }

    #[test]
    fn a_mark_is_claimed_per_user_and_item() {
        assert_ne!(sent_key("a", "1"), sent_key("b", "1"));
        assert_ne!(sent_key("a", "1"), sent_key("a", "2"));
    }

    #[test]
    fn a_mark_is_sent_once_and_never_while_another_stop_claims_it() {
        assert!(claimed(false, || true));
        assert!(!claimed(false, || false));
        assert!(!claimed(true, || panic!("no claim once sent")));
    }

    #[test]
    fn times_are_iso_8601_in_utc() {
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso(951_782_400 + 3723), "2000-02-29T01:02:03Z");
    }
}
