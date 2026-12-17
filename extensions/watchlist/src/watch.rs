//! Playback stopped: a movie, or an episode in the list, played past 90 % leaves the list when the user wants that.

use crate::jellyfin;
use crate::store;

/// Share of the length, in percent, that counts as watched to the end.
const WATCHED: f64 = 90.0;

/// Whether playback stopped at `position` ticks is past the watched share; never when the length is unknown.
pub fn watched(position: u64, runtime: u64) -> bool {
    runtime > 0 && position as f64 * 100.0 / runtime as f64 >= WATCHED
}

/// Whether a title of `kind` leaves the list: a movie or an episode watched to the end, when the user wants that.
pub fn leaves(kind: &str, watched: bool, remove_when_watched: bool) -> bool {
    watched && remove_when_watched && matches!(kind, "Movie" | "Episode")
}

pub fn finished(user: &str, item: &str, position: u64) -> Result<(), String> {
    store::migrate(user)?;
    let lists = store::lists_of(user, item)?;
    if lists.is_empty() {
        return Ok(());
    }
    let options = store::options(user)?;
    if !options.remove_when_watched {
        return Ok(());
    }
    let found = jellyfin::item(item)?;
    if leaves(&found.kind, watched(position, found.run_time_ticks), true) {
        for list in &lists {
            store::remove(user, list, item);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_watched_from_ninety_percent() {
        assert!(watched(90, 100));
        assert!(!watched(89, 100));
        assert!(!watched(1, 0));
    }

    #[test]
    fn a_movie_or_an_episode_watched_leaves_when_the_user_wants() {
        assert!(leaves("Movie", true, true));
        assert!(leaves("Episode", true, true));
        assert!(!leaves("Series", true, true));
        assert!(!leaves("Season", true, true));
        assert!(!leaves("Movie", false, true));
        assert!(!leaves("Movie", true, false));
    }
}
