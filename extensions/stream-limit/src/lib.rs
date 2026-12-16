//! Refuses a stream when the account, or the whole server, already plays its allowed number of streams.

use larafin_sdk::{Extension, LogLevel, PlaybackDecision, Request, Response, host, t};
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

#[derive(Debug, PartialEq)]
enum Refusal {
    Account { own: u32, allowed: u32 },
    Server { allowed: u32 },
}

impl Refusal {
    fn message(&self) -> String {
        match *self {
            Refusal::Account { own, allowed } => t("refusal.account", &[("own", &own.to_string()), ("allowed", &allowed.to_string())]),
            Refusal::Server { allowed } => t("refusal.server", &[("allowed", &allowed.to_string())]),
        }
    }
}

struct Ext;

impl Extension for Ext {
    fn playback_start(item: String, user: String, device: Option<String>) -> PlaybackDecision {
        let settings = larafin_sdk::settings::<Settings>().unwrap_or_else(|e| {
            host::log(LogLevel::Warn, &format!("settings unreadable, defaults used: {e}"));
            Settings::default()
        });
        check(&settings, &user, &item, device.as_deref()).unwrap_or_else(|e| {
            host::log(LogLevel::Warn, &format!("streams not counted, playback allowed: {e}"));
            PlaybackDecision::Allow
        })
    }
}

fn check(settings: &Settings, user: &str, item: &str, device: Option<&str>) -> Result<PlaybackDecision, String> {
    if settings.exempt_admins && is_admin(user)? {
        return Ok(PlaybackDecision::Allow);
    }
    let sessions = api("/Sessions?ActiveWithinSeconds=120")?;
    Ok(match decide(&sessions, user, item, device, settings.per_user, settings.total) {
        Ok(()) => PlaybackDecision::Allow,
        Err(refusal) => PlaybackDecision::Deny(refusal.message()),
    })
}

fn is_admin(user: &str) -> Result<bool, String> {
    Ok(host::user(user).ok_or_else(|| format!("no user {user}"))?.is_admin)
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

/// Counts every other stream. The starting session is the same user on the same device (a seek or a track change
/// asks again for it); without a device, the same user on the same item.
fn decide(sessions: &Value, user: &str, item: &str, device: Option<&str>, per_user: u32, total: u32) -> Result<(), Refusal> {
    let (user, item, device) = (key(user), key(item), device.map(key));
    let (mut own, mut others) = (0u32, 0u32);
    for session in sessions.as_array().into_iter().flatten() {
        let Some(playing) = session["NowPlayingItem"]["Id"].as_str() else { continue };
        let same_user = session["UserId"].as_str().is_some_and(|id| key(id) == user);
        let starting = same_user
            && match &device {
                Some(device) => session["DeviceId"].as_str().is_some_and(|id| key(id) == *device),
                None => key(playing) == item,
            };
        if starting {
            continue;
        }
        others += 1;
        own += u32::from(same_user);
    }
    if per_user > 0 && own >= per_user {
        return Err(Refusal::Account { own, allowed: per_user });
    }
    if total > 0 && others >= total {
        return Err(Refusal::Server { allowed: total });
    }
    Ok(())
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

    fn on(device: &str, mut session: Value) -> Value {
        session["DeviceId"] = json!(device);
        session
    }

    fn denied(decision: Result<(), Refusal>) -> Refusal {
        decision.expect_err("allowed")
    }

    fn allowed(decision: Result<(), Refusal>) -> bool {
        decision.is_ok()
    }

    #[test]
    fn under_the_limit_allows() {
        let sessions = json!([session("u1", Some("i1"))]);
        assert!(allowed(decide(&sessions, "u1", "i2", None, 2, 0)));
    }

    #[test]
    fn at_the_limit_denies() {
        let sessions = json!([session("u1", Some("i1")), session("u1", Some("i2"))]);
        assert_eq!(denied(decide(&sessions, "u1", "i3", None, 2, 0)), Refusal::Account { own: 2, allowed: 2 });
    }

    #[test]
    fn the_starting_session_is_not_counted() {
        let sessions = json!([on("d1", session("u1", Some("i1")))]);
        assert!(allowed(decide(&sessions, "u1", "i2", Some("d1"), 1, 1)));
        assert!(allowed(decide(&sessions, "u1", "i1", Some("d1"), 1, 1)));
    }

    #[test]
    fn another_device_on_the_same_item_counts() {
        let sessions = json!([on("d2", session("u1", Some("i1")))]);
        assert_eq!(denied(decide(&sessions, "u1", "i1", Some("d1"), 1, 0)), Refusal::Account { own: 1, allowed: 1 });
    }

    #[test]
    fn without_a_device_the_same_item_is_not_counted() {
        let sessions = json!([session("u1", Some("i1"))]);
        assert!(allowed(decide(&sessions, "u1", "i1", None, 1, 1)));
    }

    #[test]
    fn other_users_count_only_toward_total() {
        let sessions = json!([session("u2", Some("i1")), session("u2", Some("i2"))]);
        assert!(allowed(decide(&sessions, "u1", "i3", None, 1, 0)));
        assert_eq!(denied(decide(&sessions, "u1", "i3", None, 1, 2)), Refusal::Server { allowed: 2 });
    }

    #[test]
    fn dashes_and_case_are_ignored() {
        let sessions = json!([on("D-1", session("ABC-DEF", Some("01-AB")))]);
        assert!(allowed(decide(&sessions, "abcdef", "02cd", Some("d1"), 1, 0)));
        assert!(allowed(decide(&sessions, "abcdef", "01ab", Some("d-1"), 1, 0)));
        assert_eq!(denied(decide(&sessions, "abcdef", "02cd", None, 1, 0)), Refusal::Account { own: 1, allowed: 1 });
    }

    #[test]
    fn sessions_without_item_are_ignored() {
        let sessions = json!([session("u1", None), { "UserId": "u1", "NowPlayingItem": null }]);
        assert!(allowed(decide(&sessions, "u1", "i1", None, 1, 1)));
    }

    #[test]
    fn zero_means_no_limit() {
        let sessions = json!([session("u1", Some("i1")), session("u1", Some("i2")), session("u2", Some("i3"))]);
        assert!(allowed(decide(&sessions, "u1", "i4", None, 0, 0)));
    }
}
