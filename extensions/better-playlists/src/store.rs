//! The two special playlists of each user, as their ids in the extension's store.

use larafin_sdk::host;

use crate::jellyfin;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Watch,
    Listen,
}

pub const KINDS: [Kind; 2] = [Kind::Watch, Kind::Listen];

impl Kind {
    pub fn parse(text: &str) -> Option<Kind> {
        KINDS.into_iter().find(|kind| kind.name() == text)
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Watch => "watch",
            Kind::Listen => "listen",
        }
    }

    /// The playlist's media type, as Jellyfin names it.
    pub fn media(self) -> &'static str {
        match self {
            Kind::Watch => "Video",
            Kind::Listen => "Audio",
        }
    }

    /// The translation key of the playlist's name.
    pub fn title(self) -> &'static str {
        match self {
            Kind::Watch => "watchLater",
            Kind::Listen => "listenLater",
        }
    }
}

fn key(user: &str, kind: Kind) -> String {
    format!("list:{user}:{}", kind.name())
}

pub fn get(user: &str, kind: Kind) -> Option<String> {
    host::get(&key(user, kind)).and_then(|b| String::from_utf8(b).ok()).filter(|id| jellyfin::is_id(id))
}

pub fn set(user: &str, kind: Kind, id: &str) {
    host::set(&key(user, kind), id.as_bytes());
}

pub fn forget(user: &str, kind: Kind) {
    host::delete(&key(user, kind));
}

/// The ids of the user's stored lists.
pub fn lists(user: &str) -> Vec<String> {
    KINDS.into_iter().filter_map(|kind| get(user, kind)).collect()
}
