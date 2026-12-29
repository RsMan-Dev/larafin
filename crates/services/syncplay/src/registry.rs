//! Every group of the server, and the group each session is in. One lock covers both, so that a join and a leave never see each other half done.

use std::collections::{HashMap, HashSet};
use std::sync::{LazyLock, Mutex, PoisonError};

use laravel::str::Uuid;

use crate::clock::now_ms;
use crate::group::{Group, GroupInfo};
use crate::messages::update;

#[derive(Default)]
struct Groups {
    by_id: HashMap<Uuid, Group>,
    member_of: HashMap<i64, Uuid>,
}

static GROUPS: LazyLock<Mutex<Groups>> = LazyLock::new(Default::default);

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
    use laravel::str::Uuid;

    use crate::fixtures::{setup, sent, types};

    use super::*;

    fn group_id(info: &GroupInfo) -> Uuid {
        Uuid::parse_str(&info.group_id).unwrap_or_default()
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn the_last_member_leaving_removes_the_group() {
        setup();
        let (first, second) = (9_101, 9_102);
        let id = group_id(&create(first, "one", "Empty".into()));
        join(second, "two", id);
        leave(second);
        assert!(find(id).is_some());
        leave(first);
        assert!(find(id).is_none());
        assert!(!is_member(first));
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn a_member_joining_and_leaving_tells_the_others_in_order() {
        setup();
        let (first, second) = (9_103, 9_104);
        let id = group_id(&create(first, "one", "Order".into()));
        join(second, "two", id);
        leave(second);
        assert_eq!(types(first), ["GroupJoined", "StateUpdate", "UserJoined", "UserLeft"]);
        leave(first);
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn joining_an_unknown_group_keeps_the_session_in_its_own() {
        setup();
        let session = 9_105;
        let own = group_id(&create(session, "one", "Stay".into()));
        join(session, "one", Uuid::nil());
        assert!(is_member(session));
        assert_eq!(with(session, |g| g.state), Some("Idle"));
        assert!(find(own).is_some());
        assert_eq!(types(session).last().map(String::as_str), Some("GroupDoesNotExist"));
        leave(session);
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn creating_a_group_takes_the_session_out_of_its_old_one() {
        setup();
        let session = 9_106;
        let old = group_id(&create(session, "one", "Old".into()));
        create(session, "one", "New".into());
        assert!(find(old).is_none());
        leave(session);
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn a_session_outside_any_group_is_no_member_and_leaves_quietly() {
        setup();
        let session = 9_107;
        assert!(!is_member(session));
        assert!(with(session, |g| g.state).is_none());
        leave(session);
        assert!(sent(session).is_empty());
    }

    #[laravel::test(app = crate::fixtures::create)]
    fn a_newcomer_gets_the_queue_only_when_there_is_one() {
        setup();
        let (first, second) = (9_108, 9_109);
        let id = group_id(&create(first, "one", "Queue".into()));
        join(second, "two", id);
        assert!(!types(second).iter().any(|t| t == "PlayQueue"));
        with(first, |g| g.set_queue(vec!["a".into()], 0, 0));
        let third = 9_110;
        join(third, "three", id);
        assert!(types(third).iter().any(|t| t == "PlayQueue"));
        leave(first);
        leave(second);
        leave(third);
    }
}
