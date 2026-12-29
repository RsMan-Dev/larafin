//! The play queue of a group: its entries, the playing one, and the moves through them.

use serde::Serialize;

use crate::clock::{iso, now_ms};
use crate::group::Group;
use crate::messages::QueueData;

#[derive(Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Entry {
    pub item_id: String,
    pub playlist_item_id: String,
}

impl Entry {
    pub fn new(item_id: String) -> Self {
        Entry { item_id, playlist_item_id: laravel::str::uuid().simple().to_string() }
    }
}

impl Group {
    pub fn current(&self) -> Option<&Entry> {
        self.playlist.get(self.index?)
    }

    pub(crate) fn queue_data(&self, reason: &str) -> QueueData {
        QueueData { reason: reason.to_owned(), last_update: iso(self.updated), playlist: self.playlist.clone(), playing_item_index: self.index.map_or(-1, |i| i as i64),
            start_position_ticks: self.position(), is_playing: self.state == "Playing" || (self.state == "Waiting" && self.resume), shuffle_mode: self.shuffle, repeat_mode: self.repeat.clone() }
    }

    /// Sends the new queue to every member.
    pub fn queue_changed(&mut self, reason: &str) {
        self.updated = now_ms();
        self.to_all("PlayQueue", self.queue_data(reason));
    }

    /// The entry next or before the playing one, as Jellyfin's PlayQueueManager; `None` ends the queue.
    pub fn neighbour(&self, forward: bool) -> Option<usize> {
        let (at, len) = (self.index?, self.playlist.len());
        match self.repeat.as_str() {
            "RepeatOne" => Some(at),
            _ if forward => if at + 1 < len { Some(at + 1) } else { (self.repeat == "RepeatAll").then_some(0) },
            _ => if at > 0 { Some(at - 1) } else { (self.repeat == "RepeatAll").then_some(len - 1) },
        }
    }

    /// Plays entry `index` from the start; Jellyfin resumes playing after a jump even from pause.
    pub fn go_to(&mut self, index: usize, resume: bool, reason: &str) {
        self.index = Some(index);
        self.wait(resume, reason);
        self.jumped = true;
        self.position = 0;
        self.queue_changed(reason);
    }

    pub fn set_shuffle(&mut self, shuffle: bool) {
        let current = self.current().cloned();
        if shuffle {
            self.sorted.get_or_insert_with(|| self.playlist.clone());
            let mut rest: Vec<Entry> = self.playlist.iter().filter(|e| Some(*e) != current.as_ref()).cloned().collect();
            rest.sort_by_cached_key(|_| laravel::str::uuid());
            self.playlist = current.iter().cloned().chain(rest).collect();
        } else if let Some(sorted) = self.sorted.take() {
            self.playlist = sorted;
        }
        self.shuffle = if shuffle { "Shuffle" } else { "Sorted" };
        self.index = current.and_then(|c| self.playlist.iter().position(|e| *e == c));
        self.queue_changed("ShuffleMode");
    }

    /// Replaces the queue and plays it once every member has loaded it.
    pub fn set_queue(&mut self, items: Vec<String>, index: usize, ticks: i64) {
        self.playlist = items.into_iter().map(Entry::new).collect();
        (self.sorted, self.shuffle) = (None, "Sorted");
        self.index = (index < self.playlist.len()).then_some(index);
        self.wait(true, "Play");
        self.position = ticks.max(0);
        self.queue_changed("NewPlaylist");
    }

    /// Keeps the playing entry's index once the list changed; without it the group stops or moves on.
    pub fn reindex(&mut self, playing: Option<Entry>, reason: &str) {
        self.index = playing.as_ref().and_then(|p| self.playlist.iter().position(|e| e == p));
        if self.index.is_none() && playing.is_some() {
            if self.playlist.is_empty() {
                self.stop();
            } else {
                return self.go_to(0, self.state != "Paused", reason);
            }
        }
        self.queue_changed(reason);
    }
}

#[cfg(test)]
mod tests {
    use crate::fixtures::{Recorder, group};

    use super::*;

    #[laravel::test(app = crate::fixtures::create)]
    fn repeat_one_steps_onto_the_same_item() {
        let group = group("Playing", "RepeatOne", Some(0), Recorder::new(&[]));
        assert_eq!(group.neighbour(true), Some(0));
        assert_eq!(group.neighbour(false), Some(0));
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn forward_and_back_step_to_the_adjacent_entries() {
        assert_eq!(group("Playing", "RepeatNone", Some(0), Recorder::new(&[])).neighbour(true), Some(1));
        assert_eq!(group("Playing", "RepeatNone", Some(1), Recorder::new(&[])).neighbour(false), Some(0));
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn the_end_of_the_queue_has_no_next_entry_without_repeat() {
        assert_eq!(group("Playing", "RepeatNone", Some(1), Recorder::new(&[])).neighbour(true), None);
        assert_eq!(group("Playing", "RepeatNone", Some(0), Recorder::new(&[])).neighbour(false), None);
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn repeat_all_wraps_around_both_ways() {
        assert_eq!(group("Playing", "RepeatAll", Some(1), Recorder::new(&[])).neighbour(true), Some(0));
        assert_eq!(group("Playing", "RepeatAll", Some(0), Recorder::new(&[])).neighbour(false), Some(1));
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn an_empty_queue_has_no_neighbour() {
        let mut group = group("Idle", "RepeatAll", None, Recorder::new(&[]));
        group.playlist.clear();
        assert_eq!(group.neighbour(true), None);
        assert_eq!(group.neighbour(false), None);
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn reindex_without_the_playing_entry_in_an_empty_queue_stops_the_group() {
        let mut group = group("Playing", "RepeatNone", Some(0), Recorder::new(&[]));
        group.playlist.clear();
        let gone = Entry { item_id: "a".into(), playlist_item_id: "pa".into() };
        group.reindex(Some(gone), "Remove");
        assert_eq!(group.state, "Idle");
        assert!(group.current().is_none());
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn reindex_after_the_playing_entry_is_removed_plays_the_first_one() {
        let mut group = group("Playing", "RepeatNone", Some(0), Recorder::new(&[]));
        let gone = group.playlist.remove(0);
        group.reindex(Some(gone), "Remove");
        assert_eq!(group.index, Some(0));
        assert_eq!(group.current().map(|e| e.item_id.as_str()), Some("b"));
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn shuffle_off_restores_the_order_the_queue_had() {
        let mut group = group("Paused", "RepeatNone", Some(0), Recorder::new(&[]));
        let before = group.playlist.clone();
        group.set_shuffle(true);
        group.set_shuffle(false);
        // `Entry` has no Debug, so the order is compared by hand.
        assert!(group.playlist == before);
        assert_eq!(group.shuffle, "Sorted");
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn shuffle_on_an_empty_queue_leaves_nothing_playing() {
        let mut group = group("Idle", "RepeatNone", None, Recorder::new(&[]));
        group.playlist.clear();
        group.set_shuffle(true);
        assert_eq!((group.index, group.shuffle), (None, "Shuffle"));
    }
}
