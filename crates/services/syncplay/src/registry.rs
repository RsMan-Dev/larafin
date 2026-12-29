//! The SyncPlay service: every group of the server, and the group each session is in. One lock covers both, so that a join and a leave never see each other half done.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use laravel::container::{Inject, singleton};
use laravel::str::Uuid;

use crate::clock::now_ms;
use crate::group::{Group, GroupInfo};
use crate::messages::{Sender, update};

#[derive(Default)]
struct Groups {
    by_id: HashMap<Uuid, Group>,
    member_of: HashMap<i64, Uuid>,
}

/// The groups, and the sender their messages go through: the application's sockets.
pub struct SyncPlay {
    groups: Mutex<Groups>,
    sender: Arc<dyn Sender>,
}

#[singleton]
async fn syncplay(sender: Inject<dyn Sender>) -> laravel::Result<SyncPlay> {
    Ok(SyncPlay::new(sender.into()))
}

impl SyncPlay {
    pub fn new(sender: Arc<dyn Sender>) -> Self {
        Self { groups: Mutex::new(Groups::default()), sender }
    }

    fn lock(&self) -> MutexGuard<'_, Groups> {
        self.groups.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `change` on the session's group, if it is in one.
    pub fn with<T>(&self, session: i64, change: impl FnOnce(&mut Group) -> T) -> Option<T> {
        let mut groups = self.lock();
        let group = groups.member_of.get(&session).copied().and_then(|id| groups.by_id.get_mut(&id))?;
        Some(change(group))
    }

    /// Whether the session is in a group: Jellyfin's `SyncPlayIsInGroup`.
    pub fn is_member(&self, session: i64) -> bool {
        self.lock().member_of.contains_key(&session)
    }

    pub fn create(&self, session: i64, user: &str, name: String) -> GroupInfo {
        let mut groups = self.lock();
        groups.leave(&*self.sender, session);
        let id = laravel::str::uuid();
        let mut group = Group {
            id, sender: self.sender.clone(), name, state: "Idle", members: HashMap::from([(session, user.to_owned())]), ready: HashSet::new(), ignore_wait: HashSet::new(),
            pings: HashMap::new(), jumped: false, playlist: Vec::new(), sorted: None, index: None, position: 0, since: now_ms(), resume: false, shuffle: "Sorted", repeat: "RepeatNone".into(), updated: now_ms(),
        };
        update(&*self.sender, session, id, "GroupJoined", group.info());
        group.state_changed("Stop");
        let info = group.info();
        groups.member_of.insert(session, id);
        groups.by_id.insert(id, group);
        info
    }

    pub fn join(&self, session: i64, user: &str, id: Uuid) {
        // One lock: a group left between the check and the joining would take a member back from the dead.
        let mut groups = self.lock();
        // As Jellyfin: an unknown group answers and leaves the caller in the group it is in.
        if !groups.by_id.contains_key(&id) {
            return update(&*self.sender, session, Uuid::nil(), "GroupDoesNotExist", "");
        }
        if groups.member_of.get(&session) != Some(&id) {
            groups.leave(&*self.sender, session);
        }
        let Some(group) = groups.by_id.get_mut(&id) else { return };
        group.to_all("UserJoined", user);
        group.members.insert(session, user.to_owned());
        update(&*self.sender, session, id, "GroupJoined", group.info());
        if !group.playlist.is_empty() {
            update(&*self.sender, session, id, "PlayQueue", group.queue_data("NewPlaylist"));
        }
        if group.state == "Playing" {
            let item = group.current().map(|e| e.playlist_item_id.clone());
            group.buffering(session, item.as_deref());
        }
        groups.member_of.insert(session, id);
    }

    pub fn leave(&self, session: i64) {
        self.lock().leave(&*self.sender, session);
    }

    pub fn list(&self) -> Vec<GroupInfo> {
        self.lock().by_id.values().map(Group::info).collect()
    }

    pub fn find(&self, id: Uuid) -> Option<GroupInfo> {
        self.lock().by_id.get(&id).map(Group::info)
    }
}

impl Groups {
    fn leave(&mut self, sender: &dyn Sender, session: i64) {
        let Some(id) = self.member_of.remove(&session) else { return };
        let Some(group) = self.by_id.get_mut(&id) else { return };
        let name = group.members.remove(&session).unwrap_or_default();
        group.ready.remove(&session); group.ignore_wait.remove(&session);
        update(sender, session, id, "GroupLeft", id.simple().to_string());
        group.to_all("UserLeft", name);
        if group.members.is_empty() {
            self.by_id.remove(&id);
        } else {
            group.check_ready("Ready");
        }
    }
}

#[cfg(test)]
mod tests {
    use laravel::str::Uuid;

    use laravel::Application;

    use crate::fixtures::Recorder;

    use super::*;

    fn group_id(info: &GroupInfo) -> Uuid {
        Uuid::parse_str(&info.group_id).unwrap_or_default()
    }

    #[laravel::test(app = crate::fixtures::with_sender)]
    async fn the_service_resolves_from_the_container(_app: Application) -> laravel::Result<()> {
        let syncplay = laravel::resolve::<SyncPlay>().await?;
        assert!(!syncplay.is_member(1));
        Ok(())
    }

    #[laravel::test(app = crate::fixtures::create)]
    async fn the_service_needs_the_sockets_contract(_app: Application) {
        // Without the contract registered, the factory cannot build the service: its error names the contract.
        let error = laravel::resolve::<SyncPlay>().await.err().map(|error| error.to_string()).unwrap_or_default();
        assert!(error.contains("Sender"), "{error}");
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn the_last_member_leaving_removes_the_group() {
        let (first, second) = (1, 2);
        let syncplay = SyncPlay::new(Recorder::new(&[first, second]));
        let id = group_id(&syncplay.create(first, "one", "Empty".into()));
        syncplay.join(second, "two", id);
        syncplay.leave(second);
        assert!(syncplay.find(id).is_some());
        syncplay.leave(first);
        assert!(syncplay.find(id).is_none());
        assert!(!syncplay.is_member(first));
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn a_member_joining_and_leaving_tells_the_others_in_order() {
        let (first, second) = (1, 2);
        let recorder = Recorder::new(&[first, second]);
        let syncplay = SyncPlay::new(recorder.clone());
        let id = group_id(&syncplay.create(first, "one", "Order".into()));
        syncplay.join(second, "two", id);
        syncplay.leave(second);
        assert_eq!(recorder.types(first), ["GroupJoined", "StateUpdate", "UserJoined", "UserLeft"]);
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn joining_an_unknown_group_keeps_the_session_in_its_own() {
        let session = 1;
        let recorder = Recorder::new(&[session]);
        let syncplay = SyncPlay::new(recorder.clone());
        let own = group_id(&syncplay.create(session, "one", "Stay".into()));
        syncplay.join(session, "one", Uuid::nil());
        assert!(syncplay.is_member(session));
        assert_eq!(syncplay.with(session, |g| g.state), Some("Idle"));
        assert!(syncplay.find(own).is_some());
        assert_eq!(recorder.types(session).last().map(String::as_str), Some("GroupDoesNotExist"));
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn creating_a_group_takes_the_session_out_of_its_old_one() {
        let session = 1;
        let syncplay = SyncPlay::new(Recorder::new(&[session]));
        let old = group_id(&syncplay.create(session, "one", "Old".into()));
        syncplay.create(session, "one", "New".into());
        assert!(syncplay.find(old).is_none());
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn a_session_outside_any_group_is_no_member_and_leaves_quietly() {
        let session = 1;
        let recorder = Recorder::new(&[session]);
        let syncplay = SyncPlay::new(recorder.clone());
        assert!(!syncplay.is_member(session));
        assert!(syncplay.with(session, |g| g.state).is_none());
        syncplay.leave(session);
        assert!(recorder.sent(session).is_empty());
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn a_newcomer_gets_the_queue_only_when_there_is_one() {
        let (first, second, third) = (1, 2, 3);
        let recorder = Recorder::new(&[first, second, third]);
        let syncplay = SyncPlay::new(recorder.clone());
        let id = group_id(&syncplay.create(first, "one", "Queue".into()));
        syncplay.join(second, "two", id);
        assert!(!recorder.types(second).iter().any(|t| t == "PlayQueue"));
        syncplay.with(first, |g| g.set_queue(vec!["a".into()], 0, 0));
        syncplay.join(third, "three", id);
        assert!(recorder.types(third).iter().any(|t| t == "PlayQueue"));
    }
}
