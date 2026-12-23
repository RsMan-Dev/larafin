//! SyncPlay: sessions that watch the same queue together. Groups live in memory, as in Jellyfin;
//! every change goes to the members over their socket.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, PoisonError};

use laravel::str::Uuid;
use serde::Serialize;

use crate::jellyfin::socket;

const TICKS_PER_MS: i64 = 10_000;
/// How far ahead a group-wide unpause is scheduled, so every member gets it in time.
const LEAD_MS: i64 = 500;
/// Jellyfin's DefaultPing, MaxPing, MaxPlaybackOffset, MaxCatchUpOffset and TimeSyncOffset, in milliseconds.
const DEFAULT_PING_MS: i64 = 500;
const MAX_PING_MS: i64 = 10_000;
const MAX_PLAYBACK_MS: i64 = 500;
const MAX_CATCH_UP_MS: i64 = 60_000;
const TIME_SYNC_MS: i64 = 2_000;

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

pub struct Group {
    id: Uuid,
    name: String,
    state: &'static str,
    members: HashMap<i64, String>,
    ready: HashSet<i64>,
    ignore_wait: HashSet<i64>,
    pings: HashMap<i64, i64>,
    /// Set by a seek or a new item, as Jellyfin's PositionJumped: a member may then lag further behind before it is sought back.
    jumped: bool,
    pub playlist: Vec<Entry>,
    sorted: Option<Vec<Entry>>,
    pub index: Option<usize>,
    position: i64,
    since: i64,
    resume: bool,
    shuffle: &'static str,
    pub repeat: String,
    updated: i64,
}

#[derive(Default)]
struct Groups {
    by_id: HashMap<Uuid, Group>,
    member_of: HashMap<i64, Uuid>,
}

static GROUPS: LazyLock<Mutex<Groups>> = LazyLock::new(Default::default);

fn now_ms() -> i64 {
    laravel::now().timestamp().as_millisecond()
}

fn iso(ms: i64) -> String {
    laravel::time::Timestamp::from_millisecond(ms).map(|t| t.to_string()).unwrap_or_default()
}

/// The envelope of a group message: `Type` names the change, `Data` carries it.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct GroupUpdate<T: Serialize> {
    group_id: String,
    #[serde(rename = "Type")]
    kind: String,
    data: T,
}

fn update(session: i64, group: Uuid, kind: &str, data: impl Serialize) {
    socket::send(session, "SyncPlayGroupUpdate", GroupUpdate { group_id: group.simple().to_string(), kind: kind.to_owned(), data });
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct GroupInfo {
    group_id: String,
    group_name: String,
    state: &'static str,
    participants: Vec<String>,
    last_updated_at: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct QueueData {
    reason: String,
    last_update: String,
    playlist: Vec<Entry>,
    playing_item_index: i64,
    start_position_ticks: i64,
    is_playing: bool,
    shuffle_mode: &'static str,
    repeat_mode: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct Command {
    group_id: String,
    /// The nil id with nothing playing, as Jellyfin: the apps refuse a null.
    playlist_item_id: String,
    when: String,
    position_ticks: i64,
    command: String,
    emitted_at: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct StateUpdate {
    state: &'static str,
    reason: String,
}

impl Group {
    fn position(&self) -> i64 {
        match self.state {
            "Playing" => self.position + (now_ms() - self.since).max(0) * TICKS_PER_MS,
            _ => self.position,
        }
    }

    fn freeze(&mut self) {
        self.position = self.position();
        self.since = now_ms();
    }

    pub fn current(&self) -> Option<&Entry> {
        self.playlist.get(self.index?)
    }

    pub fn info(&self) -> GroupInfo {
        GroupInfo { group_id: self.id.simple().to_string(), group_name: self.name.clone(), state: self.state, participants: self.members.values().cloned().collect(), last_updated_at: iso(self.updated) }
    }

    fn to_all(&self, kind: &str, data: impl Serialize) {
        self.members.keys().for_each(|s| update(*s, self.id, kind, &data));
    }

    fn queue_data(&self, reason: &str) -> QueueData {
        QueueData { reason: reason.to_owned(), last_update: iso(self.updated), playlist: self.playlist.clone(), playing_item_index: self.index.map_or(-1, |i| i as i64),
            start_position_ticks: self.position(), is_playing: self.state == "Playing" || (self.state == "Waiting" && self.resume), shuffle_mode: self.shuffle, repeat_mode: self.repeat.clone() }
    }

    /// Sends the new queue to every member.
    pub fn queue_changed(&mut self, reason: &str) {
        self.updated = now_ms();
        self.to_all("PlayQueue", self.queue_data(reason));
    }

    fn command(&self, command: &str, when: i64) {
        self.members.keys().for_each(|s| self.command_to(*s, command, when));
    }

    fn command_to(&self, session: i64, command: &str, when: i64) {
        let data = Command { group_id: self.id.simple().to_string(), playlist_item_id: self.current().map_or_else(|| laravel::str::Uuid::nil().simple().to_string(), |e| e.playlist_item_id.clone()),
            when: iso(when), position_ticks: self.position, command: command.to_owned(), emitted_at: iso(now_ms()) };
        socket::send(session, "SyncPlayCommand", &data);
    }

    fn state_changed(&mut self, reason: &str) {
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
    fn check_ready(&mut self, reason: &str) {
        let pending = self.members.keys().any(|s| socket::connected(*s) && !self.ready.contains(s) && !self.ignore_wait.contains(s));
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
        update(session, self.id, "PlayQueue", self.queue_data("SetCurrentItem"));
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

/// Runs `change` on the session's group, if it is in one.
pub fn with<T>(session: i64, change: impl FnOnce(&mut Group) -> T) -> Option<T> {
    let mut groups = GROUPS.lock().unwrap_or_else(PoisonError::into_inner);
    let group = groups.member_of.get(&session).copied().and_then(|id| groups.by_id.get_mut(&id))?;
    Some(change(group))
}

/// Whether the session is in a group: Jellyfin's `SyncPlayIsInGroup`.
pub fn is_member(session: i64) -> bool {
    GROUPS.lock().unwrap_or_else(PoisonError::into_inner).member_of.contains_key(&session)
}

pub fn create(session: i64, user: &str, name: String) -> GroupInfo {
    let mut groups = GROUPS.lock().unwrap_or_else(PoisonError::into_inner);
    groups.leave(session);
    let id = laravel::str::uuid();
    let mut group = Group {
        id, name, state: "Idle", members: HashMap::from([(session, user.to_owned())]), ready: HashSet::new(), ignore_wait: HashSet::new(),
        pings: HashMap::new(), jumped: false, playlist: Vec::new(), sorted: None, index: None, position: 0, since: now_ms(), resume: false, shuffle: "Sorted", repeat: "RepeatNone".into(), updated: now_ms(),
    };
    update(session, id, "GroupJoined", group.info());
    group.state_changed("Stop");
    let info = group.info();
    groups.member_of.insert(session, id);
    groups.by_id.insert(id, group);
    info
}

pub fn join(session: i64, user: &str, id: Uuid) {
    // One lock: a group left between the check and the joining would take a member back from the dead.
    let mut groups = GROUPS.lock().unwrap_or_else(PoisonError::into_inner);
    // As Jellyfin: an unknown group answers and leaves the caller in the group it is in.
    if !groups.by_id.contains_key(&id) {
        return update(session, Uuid::nil(), "GroupDoesNotExist", "");
    }
    if groups.member_of.get(&session) != Some(&id) {
        groups.leave(session);
    }
    let Some(group) = groups.by_id.get_mut(&id) else { return };
    group.to_all("UserJoined", user);
    group.members.insert(session, user.to_owned());
    update(session, id, "GroupJoined", group.info());
    if !group.playlist.is_empty() {
        update(session, id, "PlayQueue", group.queue_data("NewPlaylist"));
    }
    if group.state == "Playing" {
        let item = group.current().map(|e| e.playlist_item_id.clone());
        group.buffering(session, item.as_deref());
    }
    groups.member_of.insert(session, id);
}

pub fn leave(session: i64) {
    GROUPS.lock().unwrap_or_else(PoisonError::into_inner).leave(session);
}

impl Groups {
    fn leave(&mut self, session: i64) {
        let Some(id) = self.member_of.remove(&session) else { return };
        let Some(group) = self.by_id.get_mut(&id) else { return };
        let name = group.members.remove(&session).unwrap_or_default();
        group.ready.remove(&session); group.ignore_wait.remove(&session);
        update(session, id, "GroupLeft", id.simple().to_string());
        group.to_all("UserLeft", name);
        if group.members.is_empty() {
            self.by_id.remove(&id);
        } else {
            group.check_ready("Ready");
        }
    }
}

pub fn list() -> Vec<GroupInfo> {
    GROUPS.lock().unwrap_or_else(PoisonError::into_inner).by_id.values().map(Group::info).collect()
}

pub fn find(id: Uuid) -> Option<GroupInfo> {
    GROUPS.lock().unwrap_or_else(PoisonError::into_inner).by_id.get(&id).map(Group::info)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(state: &'static str, repeat: &str, index: Option<usize>) -> Group {
        Group {
            id: Uuid::nil(), name: String::new(), state, members: HashMap::new(), ready: HashSet::new(), ignore_wait: HashSet::new(), pings: HashMap::new(), jumped: false,
            playlist: ["a", "b"].map(|i| Entry { item_id: i.into(), playlist_item_id: format!("p{i}") }).to_vec(), sorted: None, index, position: 0, since: 0,
            resume: false, shuffle: "Sorted", repeat: repeat.into(), updated: 0,
        }
    }

    #[test]
    fn only_the_playing_item_counts_as_playing() {
        let group = group("Playing", "RepeatNone", Some(0));
        assert!(group.plays(Some("pa")));
        assert!(!group.plays(Some("pb")));
        assert!(!group.plays(None));
    }

    #[test]
    fn a_missing_item_plays_only_when_nothing_does() {
        assert!(group("Idle", "RepeatNone", None).plays(None));
        assert!(!group("Idle", "RepeatNone", None).plays(Some("pa")));
    }

    #[test]
    fn repeat_one_steps_onto_the_same_item() {
        let group = group("Playing", "RepeatOne", Some(0));
        assert_eq!(group.neighbour(true), Some(0));
        assert_eq!(group.neighbour(false), Some(0));
    }
}
