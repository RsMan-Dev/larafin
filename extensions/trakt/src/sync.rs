//! The scheduled task: what each linked user watched on Trakt is marked as played here. Nothing is unmarked.

use std::collections::{HashMap, HashSet};

use larafin_sdk::{LogLevel, host};
use serde::Deserialize;

use crate::jellyfin;
use crate::trakt::{self, Ids, Settings};

#[derive(Deserialize)]
struct WatchedMovie {
    movie: Title,
}

#[derive(Deserialize)]
struct WatchedShow {
    show: Title,
    #[serde(default)]
    seasons: Vec<Season>,
}

#[derive(Deserialize)]
struct Title {
    ids: Ids,
}

#[derive(Deserialize)]
struct Season {
    number: u32,
    episodes: Vec<Episode>,
}

#[derive(Deserialize)]
struct Episode {
    number: u32,
}

/// The ids of the watched movies, each key a title's id.
fn watched_movies(movies: &[WatchedMovie]) -> HashSet<String> {
    movies.iter().flat_map(|m| m.movie.ids.keys()).collect()
}

/// The watched episodes (season, number) of each show, under each of its ids.
fn watched_episodes(shows: &[WatchedShow]) -> HashMap<String, HashSet<(u32, u32)>> {
    let mut index: HashMap<String, HashSet<(u32, u32)>> = HashMap::new();
    for show in shows {
        let episodes: Vec<(u32, u32)> = show.seasons.iter().flat_map(|s| s.episodes.iter().map(move |e| (s.number, e.number))).collect();
        for key in show.show.ids.keys() {
            index.entry(key).or_default().extend(episodes.iter().copied());
        }
    }
    index
}

pub fn run(settings: &Settings) -> Result<(), String> {
    for user in trakt::linked_users() {
        if let Err(e) = sync_user(settings, &user) {
            host::log(LogLevel::Warn, &format!("sync: {e}"));
        }
    }
    Ok(())
}

fn sync_user(settings: &Settings, user: &str) -> Result<(), String> {
    let Some(token) = trakt::access(settings, user)? else { return Ok(()) };
    let token = token.as_str();
    let movies: Vec<WatchedMovie> = trakt::get(settings, "/sync/watched/movies", token)?;
    let shows: Vec<WatchedShow> = trakt::get(settings, "/sync/watched/shows", token)?;
    let seen = watched_movies(&movies);
    for item in jellyfin::list(user, "IncludeItemTypes=Movie&IsPlayed=false")? {
        if Ids::of(&item.provider_ids).keys().iter().any(|k| seen.contains(k)) {
            mark(user, &item.id);
        }
    }
    let watched = watched_episodes(&shows);
    let series: HashMap<String, Ids> = jellyfin::list(user, "IncludeItemTypes=Series")?.into_iter().map(|s| (s.id, Ids::of(&s.provider_ids))).collect();
    for episode in jellyfin::list(user, "IncludeItemTypes=Episode&IsPlayed=false")? {
        let (Some(show), Some(season), Some(number)) = (episode.series_id.as_ref().and_then(|id| series.get(id)), episode.parent_index_number, episode.index_number) else { continue };
        if show.keys().iter().any(|k| watched.get(k).is_some_and(|eps| eps.contains(&(season, number)))) {
            mark(user, &episode.id);
        }
    }
    Ok(())
}

fn mark(user: &str, item: &str) {
    if let Err(e) = jellyfin::mark_played(user, item) {
        host::log(LogLevel::Warn, &format!("mark played: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(imdb: &str, tmdb: u64) -> Ids {
        Ids { imdb: Some(imdb.into()), tmdb: Some(tmdb), tvdb: None }
    }

    #[test]
    fn a_watched_title_is_found_by_any_of_its_ids() {
        let movies: Vec<WatchedMovie> = serde_json::from_str(r#"[{"movie":{"ids":{"trakt":1,"imdb":"tt1","tmdb":550}}}]"#).unwrap();
        let seen = watched_movies(&movies);
        assert!(ids("tt1", 1).keys().iter().any(|k| seen.contains(k)));
        assert!(!ids("tt2", 2).keys().iter().any(|k| seen.contains(k)));
    }

    #[test]
    fn a_show_lists_its_watched_episodes_under_its_ids() {
        let shows: Vec<WatchedShow> = serde_json::from_str(r#"[{"show":{"ids":{"tvdb":7,"imdb":"tt9"}},"seasons":[{"number":1,"episodes":[{"number":3}]}]}]"#).unwrap();
        let index = watched_episodes(&shows);
        assert!(index["tvdb:7"].contains(&(1, 3)));
        assert!(index["imdb:tt9"].contains(&(1, 3)));
        assert!(!index.contains_key("tmdb:1"));
    }
}
