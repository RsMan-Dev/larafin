//! The picture size a device's stream takes: a new size waits until its rate has stood for `SIZE_HOLD`.

use std::time::{Duration, Instant};

use crate::links::Links;

/// The time a new picture size must stay what the rate permits before the stream takes it: a short swing of the rate
/// keeps the picture, only its bitrate moves.
const SIZE_HOLD: Duration = Duration::from_secs(10);

/// A device's picture size, and the size its rate permits since when.
pub(crate) type HeldSize = ((i64, i64), Option<((i64, i64), Instant)>);

impl Links {
    /// The picture size for the device's next segment, from the size its rate permits now (`candidate`): the size held until
    /// the candidate has stood for `SIZE_HOLD`, then the candidate. The first size, and one of half the pixels or less, is taken
    /// at once.
    pub fn held_size(&self, device: &str, candidate: (i64, i64)) -> (i64, i64) {
        self.held_size_at(&self.key(device), candidate, Instant::now(), true)
    }

    /// `held_size` as a playlist GET reads it: the size the segment would take, nothing held (a GET starts no stream).
    pub fn held_size_peek(&self, device: &str, candidate: (i64, i64)) -> (i64, i64) {
        self.held_size_at(&self.key(device), candidate, Instant::now(), false)
    }

    fn held_size_at(&self, device: &str, candidate: (i64, i64), now: Instant, settle: bool) -> (i64, i64) {
        let mut sizes = self.sizes.lock().unwrap();
        let mut state = sizes.get(device).cloned().unwrap_or((candidate, None));
        let (held, pending) = (&mut state.0, &mut state.1);
        if candidate == *held {
            *pending = None;
        } else if 2 * candidate.0 * candidate.1 <= held.0 * held.1 {
            // The rate fell far: at the held size the picture would be blocks.
            *held = candidate;
            *pending = None;
        } else {
            match *pending {
                Some((c, since)) if c == candidate => {
                    if now.duration_since(since) >= SIZE_HOLD {
                        *held = candidate;
                        *pending = None;
                    }
                }
                _ => *pending = Some((candidate, now)),
            }
        }
        let size = state.0;
        if settle {
            sizes.insert(device.to_owned(), state);
        }
        size
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_size_changes_only_after_it_stood_ten_seconds() {
        let links = Links::default();
        let d = "test-device-size-hold";
        let t0 = Instant::now();
        assert_eq!(links.held_size_at(d, (1280, 720), t0, true), (1280, 720), "the first size at once");
        assert_eq!(links.held_size_at(d, (1920, 1080), t0 + Duration::from_secs(3), true), (1280, 720), "a new size waits");
        assert_eq!(links.held_size_at(d, (1280, 720), t0 + Duration::from_secs(6), true), (1280, 720), "a swing back resets it");
        assert_eq!(links.held_size_at(d, (1920, 1080), t0 + Duration::from_secs(9), true), (1280, 720));
        assert_eq!(links.held_size_at(d, (1920, 1080), t0 + Duration::from_secs(18), true), (1280, 720), "9 s is not 10");
        assert_eq!(links.held_size_at(d, (1920, 1080), t0 + Duration::from_secs(19), true), (1920, 1080), "10 s: taken");
    }

    #[test]
    fn a_peek_holds_nothing() {
        let links = Links::default();
        assert_eq!(links.held_size_peek("test-device-size-peek", (1280, 720)), (1280, 720));
        assert!(links.sizes.lock().unwrap().is_empty());
    }
}
