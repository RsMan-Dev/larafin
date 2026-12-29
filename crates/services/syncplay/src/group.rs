//! One group and its state: who is in it, and whether it waits, plays or is paused. Each change is sent to the members.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use laravel::str::Uuid;
use serde::Serialize;

use crate::clock::{iso, now_ms};
use crate::messages::{self, Command, Sender, StateUpdate};
use crate::queue::Entry;

const TICKS_PER_MS: i64 = 10_000;
/// How far ahead a group-wide unpause is scheduled, so every member gets it in time.
const LEAD_MS: i64 = 500;
/// Jellyfin's DefaultPing, MaxPing, MaxPlaybackOffset, MaxCatchUpOffset and TimeSyncOffset, in milliseconds.
const DEFAULT_PING_MS: i64 = 500;
const MAX_PING_MS: i64 = 10_000;
const MAX_PLAYBACK_MS: i64 = 500;
const MAX_CATCH_UP_MS: i64 = 60_000;
const TIME_SYNC_MS: i64 = 2_000;

pub struct Group {
    pub(crate) id: Uuid,
    /// Where the group's messages go: the same sender as its service's.
    pub(crate) sender: Arc<dyn Sender>,
    pub(crate) name: String,
    pub(crate) state: &'static str,
    pub(crate) members: HashMap<i64, String>,
    pub(crate) ready: HashSet<i64>,
    pub(crate) ignore_wait: HashSet<i64>,
    pub(crate) pings: HashMap<i64, i64>,
    /// Set by a seek or a new item, as Jellyfin's PositionJumped: a member may then lag further behind before it is sought back.
    pub(crate) jumped: bool,
    pub playlist: Vec<Entry>,
    pub(crate) sorted: Option<Vec<Entry>>,
    pub index: Option<usize>,
    pub(crate) position: i64,
    pub(crate) since: i64,
    pub(crate) resume: bool,
    pub(crate) shuffle: &'static str,
    pub repeat: String,
    pub(crate) updated: i64,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct GroupInfo {
    pub(crate) group_id: String,
    group_name: String,
    state: &'static str,
    participants: Vec<String>,
    last_updated_at: String,
}

impl Group {
    pub(crate) fn position(&self) -> i64 {
        match self.state {
            "Playing" => self.position + (now_ms() - self.since).max(0) * TICKS_PER_MS,
            _ => self.position,
        }
    }

    pub(crate) fn freeze(&mut self) {
        self.position = self.position();
        self.since = now_ms();
    }

    pub fn info(&self) -> GroupInfo {
        GroupInfo { group_id: self.id.simple().to_string(), group_name: self.name.clone(), state: self.state, participants: self.members.values().cloned().collect(), last_updated_at: iso(self.updated) }
    }

    pub(crate) fn to_all(&self, kind: &str, data: impl Serialize) {
        self.members.keys().for_each(|s| messages::update(&*self.sender, *s, self.id, kind, &data));
    }

    fn command(&self, command: &str, when: i64) {
        self.members.keys().for_each(|s| self.command_to(*s, command, when));
    }

    fn command_to(&self, session: i64, command: &str, when: i64) {
        let data = Command { group_id: self.id.simple().to_string(), playlist_item_id: self.current().map_or_else(|| laravel::str::Uuid::nil().simple().to_string(), |e| e.playlist_item_id.clone()),
            when: iso(when), position_ticks: self.position, command: command.to_owned(), emitted_at: iso(now_ms()) };
        messages::deliver(&*self.sender, session, "SyncPlayCommand", &data);
    }

    pub(crate) fn state_changed(&mut self, reason: &str) {
        self.updated = now_ms();
        self.to_all("StateUpdate", StateUpdate { state: self.state, reason: reason.to_owned() });
    }

    /// Holds the group until every member is ready; `resume` plays it afterwards.
    pub fn wait(&mut self, resume: bool, reason: &str) {
        self.freeze();
        self.state = "Waiting";
        self.resume = resume;
        self.jumped = false;
        self.ready.clear();
        self.state_changed(reason);
    }

    /// The delay of a group-wide unpause: twice the highest ping of the members, as Jellyfin's ready handler.
    fn lead(&self) -> i64 {
        let highest = self.members.keys().map(|s| self.pings.get(s).copied().unwrap_or(DEFAULT_PING_MS)).max().unwrap_or(DEFAULT_PING_MS);
        (highest * 2).max(DEFAULT_PING_MS)
    }

    fn play(&mut self, reason: &str, lead: i64) {
        let when = now_ms() + lead;
        self.since = when;
        self.state = "Playing";
        self.command("Unpause", when);
        self.state_changed(reason);
    }

    /// Leaves the wait once no connected member is still loading.
    pub(crate) fn check_ready(&mut self, reason: &str) {
        let pending = self.members.keys().any(|s| self.sender.connected(*s) && !self.ready.contains(s) && !self.ignore_wait.contains(s));
        if self.state != "Waiting" || pending {
            return;
        }
        if self.resume && self.current().is_some() {
            let lead = self.lead();
            self.play(reason, lead);
        } else {
            self.state = "Paused";
            self.state_changed(reason);
        }
    }

    pub fn pause(&mut self) {
        self.freeze();
        if self.state == "Waiting" {
            self.resume = false;
        } else {
            self.state = "Paused";
        }
        self.command("Pause", now_ms());
        self.state_changed("Pause");
    }

    pub fn unpause(&mut self) {
        match self.state {
            "Paused" | "Idle" if self.current().is_some() => self.play("Unpause", LEAD_MS),
            "Waiting" => {
                self.resume = true;
                self.check_ready("Unpause");
            }
            _ => {}
        }
    }

    pub fn stop(&mut self) {
        (self.state, self.position, self.resume) = ("Idle", 0, false);
        self.command("Stop", now_ms());
        self.state_changed("Stop");
    }

    pub fn seek(&mut self, ticks: i64) {
        let resume = self.state == "Playing" || (self.state == "Waiting" && self.resume);
        self.wait(resume, "Seek");
        self.jumped = true;
        self.position = ticks.max(0);
        self.command("Seek", now_ms());
    }

    /// Whether a member's item is the playing one; another one is sent the queue and waits, as Jellyfin's WaitingGroupState.
    /// Jellyfin compares the ids as they are: a missing one is an empty id, which only matches when nothing plays.
    fn plays(&self, item: Option<&str>) -> bool {
        self.current().map_or("", |e| e.playlist_item_id.as_str()) == item.unwrap_or_default()
    }

    fn on_wrong_item(&mut self, session: i64, item: Option<&str>) -> bool {
        if self.plays(item) {
            return false;
        }
        self.ready.remove(&session);
        messages::update(&*self.sender, session, self.id, "PlayQueue", self.queue_data("SetCurrentItem"));
        true
    }

    pub fn buffering(&mut self, session: i64, item: Option<&str>) {
        if self.on_wrong_item(session, item) {
            return;
        }
        if self.state == "Playing" {
            self.freeze();
            (self.state, self.resume) = ("Waiting", true);
            self.ready = self.members.keys().copied().filter(|s| *s != session).collect();
            self.command("Pause", now_ms());
            self.state_changed("Buffer");
        } else {
            self.ready.remove(&session);
            // Paused, or waiting without a resume: the buffering member stays paused.
            if self.state == "Paused" || (self.state == "Waiting" && !self.resume) {
                self.command_to(session, "Pause", now_ms());
            }
        }
    }

    pub fn ping(&mut self, session: i64, ms: i64) {
        self.pings.insert(session, ms.clamp(0, MAX_PING_MS));
    }

    /// A member that is ready at another position, as Jellyfin's WaitingGroupState: `sent` is when it reported it, in ms.
    /// It is sought back to the group's position and waits again, unless it is within the tolerance.
    pub fn ready(&mut self, session: i64, item: Option<&str>, sent: Option<i64>, position: i64, playing: bool) {
        if self.on_wrong_item(session, item) {
            return;
        }
        let elapsed = sent.map_or(0, |when| now_ms() - when);
        let elapsed = if playing && elapsed.abs() <= TIME_SYNC_MS { elapsed } else { 0 };
        let lost = if self.resume {
            let tolerance = if playing && !self.jumped { MAX_CATCH_UP_MS } else { MAX_PLAYBACK_MS };
            (self.position - (position + elapsed * TICKS_PER_MS)).abs() > tolerance * TICKS_PER_MS
        } else {
            (self.position - position).abs() > MAX_PLAYBACK_MS * TICKS_PER_MS
        };
        if self.state == "Waiting" && lost {
            self.ready.remove(&session);
            self.command_to(session, "Seek", now_ms());
            return;
        }
        self.ready.insert(session);
        self.check_ready("Ready");
    }

    pub fn ignore_wait(&mut self, session: i64, on: bool) {
        if on { self.ignore_wait.insert(session) } else { self.ignore_wait.remove(&session) };
        self.check_ready("IgnoreWait");
    }
}

#[cfg(test)]
mod tests {
    use crate::fixtures::{Recorder, group};

    #[laravel::test(app = crate::fixtures::create)]
    fn only_the_playing_item_counts_as_playing() {
        let group = group("Playing", "RepeatNone", Some(0), Recorder::new(&[]));
        assert!(group.plays(Some("pa")));
        assert!(!group.plays(Some("pb")));
        assert!(!group.plays(None));
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn a_missing_item_plays_only_when_nothing_does() {
        assert!(group("Idle", "RepeatNone", None, Recorder::new(&[])).plays(None));
        assert!(!group("Idle", "RepeatNone", None, Recorder::new(&[])).plays(Some("pa")));
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn a_stop_on_an_empty_group_leaves_it_idle_at_zero() {
        let mut group = group("Paused", "RepeatNone", None, Recorder::new(&[]));
        group.stop();
        assert_eq!((group.state, group.position), ("Idle", 0));
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn unpause_with_nothing_queued_changes_nothing() {
        let mut group = group("Idle", "RepeatNone", None, Recorder::new(&[]));
        group.unpause();
        assert_eq!(group.state, "Idle");
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn a_seek_sends_the_negative_position_as_zero() {
        let mut group = group("Paused", "RepeatNone", Some(0), Recorder::new(&[]));
        group.seek(-5);
        assert_eq!(group.position, 0);
        assert_eq!(group.state, "Waiting");
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn a_connected_member_that_is_not_ready_keeps_the_group_waiting() {
        let (first, second) = (1, 2);
        let mut group = group("Waiting", "RepeatNone", Some(0), Recorder::new(&[second]));
        group.members.insert(first, "a".into());
        group.members.insert(second, "b".into());
        group.resume = true;
        group.check_ready("Ready");
        assert_eq!(group.state, "Waiting");
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn ignoring_the_wait_releases_a_connected_member_that_is_not_ready() {
        let (first, second) = (1, 2);
        let mut group = group("Waiting", "RepeatNone", Some(0), Recorder::new(&[second]));
        group.members.insert(first, "a".into());
        group.members.insert(second, "b".into());
        group.resume = true;
        group.ignore_wait(second, true);
        assert_eq!(group.state, "Playing");
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn a_pause_while_waiting_stays_paused_once_the_members_are_ready() {
        let session = 1;
        let recorder = Recorder::new(&[session]);
        let mut group = group("Waiting", "RepeatNone", Some(0), recorder.clone());
        group.members.insert(session, "a".into());
        group.resume = true;
        group.pause();
        assert_eq!(group.state, "Waiting");
        group.ready(session, Some("pa"), None, 0, false);
        assert_eq!(group.state, "Paused");
        assert_eq!(recorder.types(session).last().map(String::as_str), Some("StateUpdate"));
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn a_pause_is_sent_to_the_members_before_the_state_changes() {
        let session = 1;
        let recorder = Recorder::new(&[session]);
        let mut group = group("Playing", "RepeatNone", Some(0), recorder.clone());
        group.members.insert(session, "a".into());
        group.pause();
        assert_eq!(recorder.types(session), ["Pause", "StateUpdate"]);
    }
}
