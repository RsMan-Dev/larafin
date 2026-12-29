//! The device ids a client also goes by, and the play sessions that must end.

use std::time::Instant;

use crate::caps::HOLD;
use crate::links::Links;

impl Links {
    /// `id` names the signed-in device `device` (`aliases`).
    pub fn alias(&self, id: &str, device: &str) {
        if id != device {
            self.aliases.lock().unwrap().insert(id.to_owned(), device.to_owned());
        }
    }

    /// The signed-in device `id` names.
    pub(crate) fn key(&self, id: &str) -> String {
        self.aliases.lock().unwrap().get(id).cloned().unwrap_or_else(|| id.to_owned())
    }

    /// The signed-in device `id` names, as the device-keyed state (caps, watches, stored profiles) is kept.
    pub fn resolved(&self, id: &str) -> String {
        self.key(id)
    }

    /// The play session's stream is to end: its segments fail from now on, so the player starts it again (a native client
    /// asks PlaybackInfo again on a player error, at its position and with its tracks), at the device's cap.
    pub fn end(&self, play_session: &str) {
        let mut ended = self.ended.lock().unwrap();
        ended.retain(|_, at| at.elapsed() < HOLD);
        ended.insert(play_session.to_owned(), Instant::now());
    }

    /// Whether the play session's stream was ended (`end`).
    pub fn ended(&self, play_session: &str) -> bool {
        self.ended.lock().unwrap().contains_key(play_session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_alias_reaches_the_signed_in_device_cap() {
        let links = Links::default();
        links.caps.lock().unwrap().insert("test-signed-in".to_owned(), (5_000_000, Instant::now()));
        links.alias("test-per-user-id", "test-signed-in");
        assert_eq!(links.capped("test-per-user-id", Some(100_000_000)), Some(5_000_000));
    }

    #[test]
    fn a_device_without_an_alias_is_its_own_key() {
        assert_eq!(Links::default().resolved("test-unaliased"), "test-unaliased");
    }

    #[test]
    fn an_alias_to_itself_is_not_kept() {
        let links = Links::default();
        links.alias("test-same", "test-same");
        assert!(links.aliases.lock().unwrap().is_empty());
    }

    #[test]
    fn an_ended_play_session_stays_ended() {
        let links = Links::default();
        assert!(!links.ended("test-session"));
        links.end("test-session");
        assert!(links.ended("test-session"));
    }
}
