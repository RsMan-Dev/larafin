//! Refuses a stream when the account, or the whole server, already plays its allowed number of streams.

use larafin_sdk::{Extension, LogLevel, PlaybackDecision, Request, Response, host};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
#[serde(default)]
struct Settings {
    per_user: u32,
    total: u32,
    exempt_admins: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { per_user: 2, total: 0, exempt_admins: true }
    }
}

struct Ext;

impl Extension for Ext {
    fn playback_start(item: String, user: String) -> PlaybackDecision {
        let settings = larafin_sdk::settings::<Settings>().unwrap_or_else(|e| {
            host::log(LogLevel::Warn, &format!("settings unreadable, defaults used: {e}"));
            Settings::default()
        });
        check(&settings, &user, &item).unwrap_or_else(|e| {
            host::log(LogLevel::Warn, &format!("streams not counted, playback allowed: {e}"));
            PlaybackDecision::Allow
        })
    }
}

fn check(settings: &Settings, user: &str, item: &str) -> Result<PlaybackDecision, String> {
    if settings.exempt_admins && is_admin(user)? {
        return Ok(PlaybackDecision::Allow);
    }
    let sessions = api("/Sessions?ActiveWithinSeconds=120")?;
    Ok(decide(&sessions, user, item, settings.per_user, settings.total))
}

fn is_admin(user: &str) -> Result<bool, String> {
    let found = api(&format!("/Users/{user}"))?;
    Ok(found["Policy"]["IsAdministrator"].as_bool() == Some(true))
}

fn api(path: &str) -> Result<Value, String> {
    let response: Response = host::api(&Request::get(path))?;
    if response.status != 200 {
        return Err(format!("{path} answered {}", response.status));
    }
    response.parse()
}

/// Ids compare without dashes and in lowercase: the API and the playback hook spell them differently.
fn key(id: &str) -> String {
    id.replace('-', "").to_ascii_lowercase()
}

/// Counts the streams other than `user`'s stream of `item`, which a seek or a track change asks again for.
fn decide(sessions: &Value, user: &str, item: &str, per_user: u32, total: u32) -> PlaybackDecision {
    let (user, item) = (key(user), key(item));
    let (mut own, mut others) = (0u32, 0u32);
    for session in sessions.as_array().into_iter().flatten() {
        let Some(playing) = session["NowPlayingItem"]["Id"].as_str() else { continue };
        let same_user = session["UserId"].as_str().is_some_and(|id| key(id) == user);
        if same_user && key(playing) == item {
            continue;
        }
        others += 1;
        own += u32::from(same_user);
    }
    if per_user > 0 && own >= per_user {
        return PlaybackDecision::Deny(format!("Too many streams at once: {own} of {per_user} allowed for this account"));
    }
    if total > 0 && others >= total {
        return PlaybackDecision::Deny(format!("The server already plays its {total} allowed streams"));
    }
    PlaybackDecision::Allow
}

larafin_sdk::export!(Ext);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session(user: &str, item: Option<&str>) -> Value {
        let mut session = json!({ "Id": "s", "UserId": user, "PlayState": { "IsPaused": false } });
        if let Some(item) = item {
            session["NowPlayingItem"] = json!({ "Id": item });
        }
        session
    }

    fn denied(decision: PlaybackDecision) -> String {
        match decision {
            PlaybackDecision::Deny(message) => message,
            _ => panic!("allowed"),
        }
    }

    fn allowed(decision: PlaybackDecision) -> bool {
        matches!(decision, PlaybackDecision::Allow)
    }

    #[test]
    fn under_the_limit_allows() {
        let sessions = json!([session("u1", Some("i1"))]);
        assert!(allowed(decide(&sessions, "u1", "i2", 2, 0)));
    }

    #[test]
    fn at_the_limit_denies() {
        let sessions = json!([session("u1", Some("i1")), session("u1", Some("i2"))]);
        assert_eq!(
            denied(decide(&sessions, "u1", "i3", 2, 0)),
            "Too many streams at once: 2 of 2 allowed for this account"
        );
    }

    #[test]
    fn same_item_is_not_counted() {
        let sessions = json!([session("u1", Some("i1"))]);
        assert!(allowed(decide(&sessions, "u1", "i1", 1, 1)));
    }

    #[test]
    fn other_users_count_only_toward_total() {
        let sessions = json!([session("u2", Some("i1")), session("u2", Some("i2"))]);
        assert!(allowed(decide(&sessions, "u1", "i3", 1, 0)));
        assert_eq!(denied(decide(&sessions, "u1", "i3", 1, 2)), "The server already plays its 2 allowed streams");
    }

    #[test]
    fn dashes_and_case_are_ignored() {
        let sessions = json!([session("ABC-DEF", Some("01-AB"))]);
        assert!(allowed(decide(&sessions, "abcdef", "01ab", 1, 0)));
        assert_eq!(denied(decide(&sessions, "abcdef", "02cd", 1, 0)), "Too many streams at once: 1 of 1 allowed for this account");
    }

    #[test]
    fn sessions_without_item_are_ignored() {
        let sessions = json!([session("u1", None), { "UserId": "u1", "NowPlayingItem": null }]);
        assert!(allowed(decide(&sessions, "u1", "i1", 1, 1)));
    }

    #[test]
    fn zero_means_no_limit() {
        let sessions = json!([session("u1", Some("i1")), session("u1", Some("i2")), session("u2", Some("i3"))]);
        assert!(allowed(decide(&sessions, "u1", "i4", 0, 0)));
    }
}
