//! Playback as Trakt scrobbles it: a movie, or an episode with its show's ids, started or stopped at its progress.

use larafin_sdk::cached_json;
use serde_json::{Value, json};

use crate::jellyfin::{self, Item};
use crate::queue;
use crate::trakt::{self, Ids, Settings};

const DAY: u32 = 24 * 3600;

/// The ids of a show, kept a day: each of its episodes asks for them.
fn show_ids(id: &str) -> Result<Ids, String> {
    cached_json(&format!("show:{id}"), DAY, || Ok(Ids::of(&jellyfin::item(id)?.provider_ids)))
}

/// The scrobble body of an item; `None` for anything that is not a movie or episode, or has no id to match on.
pub fn body(item: &Item, show: Option<&Ids>, progress: f64) -> Option<Value> {
    let mut body = match item.kind.as_str() {
        "Movie" => json!({ "movie": { "ids": Ids::of(&item.provider_ids).json()? } }),
        "Episode" => {
            let ids = show?.json()?;
            let (season, number) = (item.parent_index_number?, item.index_number?);
            json!({ "show": { "ids": ids }, "episode": { "season": season, "number": number } })
        }
        _ => return None,
    };
    body["progress"] = json!(progress);
    Some(body)
}

/// Where playback is, in percent of the item's length; 0 when the length is unknown.
pub fn progress(position_ticks: u64, runtime_ticks: u64) -> f64 {
    if runtime_ticks == 0 {
        return 0.0;
    }
    (position_ticks as f64 * 100.0 / runtime_ticks as f64).clamp(0.0, 100.0)
}

/// Share of the length from which a stop counts as watched; a shorter one is a pause for Trakt, never queued as history.
const WATCHED: f64 = 80.0;

fn watched(action: &str, body: &Value) -> bool {
    action == "stop" && body["progress"].as_f64().is_some_and(|p| p >= WATCHED)
}

/// Starts (`start`) or stops (`stop`) an item on Trakt for a linked user; a stop Trakt cannot take now is queued when watched.
pub fn scrobble(settings: &Settings, action: &str, user: &str, item_id: &str, position_ticks: u64) -> Result<(), String> {
    let item = jellyfin::item(item_id)?;
    let show = match &item.series_id {
        Some(id) if item.kind == "Episode" => Some(show_ids(id)?),
        _ => None,
    };
    let Some(body) = body(&item, show.as_ref(), progress(position_ticks, item.run_time_ticks)) else { return Ok(()) };
    let outcome = match trakt::access(settings, user) {
        Ok(Some(token)) => queue::send(settings, &token, action, &body),
        Ok(None) => return Ok(()),
        Err(e) => queue::Outcome::Retry(e),
    };
    match outcome {
        queue::Outcome::Sent => Ok(()),
        queue::Outcome::Retry(e) if watched(action, &body) => {
            queue::push(user, body);
            Err(format!("{e}, queued"))
        }
        queue::Outcome::Retry(e) if action == "stop" => Err(format!("{e}, under 80 %, not queued")),
        queue::Outcome::Retry(e) => Err(e),
        queue::Outcome::Refused(status) => Err(format!("Trakt HTTP {status}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: &str, provider: &[(&str, &str)], season: Option<u32>, number: Option<u32>) -> Item {
        let provider_ids = provider.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        Item { kind: kind.into(), provider_ids, parent_index_number: season, index_number: number, ..Item::default() }
    }

    #[test]
    fn a_movie_is_sent_by_its_ids() {
        let movie = item("Movie", &[("Imdb", "tt0137523"), ("Tmdb", "550")], None, None);
        assert_eq!(body(&movie, None, 12.5).unwrap(), json!({ "movie": { "ids": { "imdb": "tt0137523", "tmdb": 550 } }, "progress": 12.5 }));
        assert!(body(&item("Movie", &[], None, None), None, 0.0).is_none());
    }

    #[test]
    fn an_episode_is_sent_with_its_show_and_its_place() {
        let episode = item("Episode", &[], Some(2), Some(5));
        let show = Ids { tvdb: Some(81189), ..Ids::default() };
        assert_eq!(body(&episode, Some(&show), 80.0).unwrap(), json!({ "show": { "ids": { "tvdb": 81189 } }, "episode": { "season": 2, "number": 5 }, "progress": 80.0 }));
        assert!(body(&episode, None, 0.0).is_none());
        assert!(body(&item("Episode", &[], None, Some(5)), Some(&show), 0.0).is_none());
    }

    #[test]
    fn only_a_stop_past_eighty_percent_is_queued_as_history() {
        let at = |p: f64| json!({ "progress": p });
        assert!(watched("stop", &at(85.0)));
        assert!(!watched("stop", &at(5.0)));
        assert!(!watched("start", &at(85.0)));
    }

    #[test]
    fn progress_is_a_percentage_of_the_length() {
        assert_eq!(progress(50, 200), 25.0);
        assert_eq!(progress(300, 200), 100.0);
        assert_eq!(progress(1, 0), 0.0);
    }
}
