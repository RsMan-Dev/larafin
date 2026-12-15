//! The videos played before an item: trailers of unwatched movies, then a pre-roll from the chosen folder.

use larafin_sdk::{LogLevel, cached_json, host};

use crate::jellyfin;
use crate::plan;
use crate::settings::Settings;

const HOUR: u32 = 3600;

/// At most 3 + 5 × trailers calls: the item, the candidates, one trailer list per candidate, the pre-roll.
pub fn lineup(item: &str, user: &str) -> Result<Vec<String>, String> {
    let settings = Settings::load();
    if !plan::accepts(&jellyfin::item(user, item)?.kind, settings.episodes) {
        return Ok(Vec::new());
    }
    let count = settings.trailers as usize;
    let trailers = if count == 0 { Vec::new() } else { trailers(item, user, &settings, count) };
    let preroll = if settings.preroll_parent.is_empty() { None } else { preroll(user, &settings.preroll_parent) };
    Ok(plan::assemble(item, trailers, preroll, count))
}

/// The first trailer of the candidate movies, until `count` are found; a failed call skips its movie.
fn trailers(item: &str, user: &str, settings: &Settings, count: usize) -> Vec<String> {
    let query = plan::trailers_query(user, count * 5, settings.unwatched_only);
    let candidates = jellyfin::list(&query).unwrap_or_else(|e| {
        warn(&e);
        Vec::new()
    });
    let mut found: Vec<String> = Vec::new();
    for movie in candidates.iter().filter(|movie| movie.id != item) {
        if found.len() == count {
            break;
        }
        match first_trailer(user, &movie.id) {
            Ok(first) => {
                if let Some(id) = first.filter(|id| !found.contains(id)) {
                    found.push(id);
                }
            }
            Err(e) => warn(&e),
        }
    }
    found
}

/// The first trailer of a movie, kept an hour per user and movie: the same movies come up again and again.
fn first_trailer(user: &str, movie: &str) -> Result<Option<String>, String> {
    cached_json(&format!("trailer:{user}:{movie}"), HOUR, || Ok(jellyfin::trailers(user, movie)?.into_iter().next().map(|trailer| trailer.id)))
}

fn preroll(user: &str, parent: &str) -> Option<String> {
    jellyfin::list(&plan::preroll_query(user, parent)).map_err(|e| warn(&e)).ok()?.into_iter().next().map(|video| video.id)
}

fn warn(error: &str) {
    host::log(LogLevel::Warn, &format!("cinema-mode: {error}"));
}
