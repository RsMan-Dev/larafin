//! Who may use the server right now: Jellyfin's checks on sign-in and on every authorized request
//! (disabled account, remote access, parental schedule).

use std::net::IpAddr;

use laravel::time::Timestamp;
use laravel::time::tz::TimeZone;

use crate::jellyfin::api::dashboard;
use crate::models::{AccessSchedule, Item, User};

/// Loopback, private and link-local addresses, or one of the dashboard's `LocalNetworkSubnets`.
pub async fn local(ip: IpAddr) -> laravel::Result<bool> {
    if private(ip) {
        return Ok(true);
    }
    let net = dashboard::network_settings().await?;
    let subnets = net["LocalNetworkSubnets"].as_array().cloned().unwrap_or_default();
    Ok(subnets.iter().filter_map(|s| s.as_str()).any(|s| within(ip, s)))
}

pub(crate) fn private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local() || ip.to_ipv4_mapped().is_some_and(|v4| private(v4.into())),
    }
}

/// `ip` inside `subnet`, written `10.0.0.0/8`, `fd00::/8` or as a single address.
fn within(ip: IpAddr, subnet: &str) -> bool {
    let (net, bits) = subnet.trim().split_once('/').map_or((subnet.trim(), None), |(n, b)| (n, b.parse::<u32>().ok()));
    let Ok(net) = net.parse::<IpAddr>() else { return false };
    match (ip.to_canonical(), net.to_canonical()) {
        (IpAddr::V4(a), IpAddr::V4(b)) => {
            let shift = 32 - bits.unwrap_or(32).min(32);
            u32::from(a).checked_shr(shift).unwrap_or(0) == u32::from(b).checked_shr(shift).unwrap_or(0)
        }
        (IpAddr::V6(a), IpAddr::V6(b)) => {
            let shift = 128 - bits.unwrap_or(128).min(128);
            u128::from(a).checked_shr(shift).unwrap_or(0) == u128::from(b).checked_shr(shift).unwrap_or(0)
        }
        _ => false,
    }
}

/// Jellyfin's `IsParentalScheduleAllowed`: no schedule allows any time, else one must hold the server's local time.
pub fn scheduled(schedules: &[AccessSchedule], at: Timestamp) -> bool {
    if schedules.is_empty() {
        return true;
    }
    let local = at.to_zoned_datetime(TimeZone::system());
    let day = local.weekday().to_sunday_zero_offset();
    let hour = f64::from(local.hour()) + f64::from(local.minute()) / 60.0 + f64::from(local.second()) / 3600.0;
    schedules.iter().any(|s| {
        let days = match s.day_of_week.as_str() {
            "Everyday" => (0..7).any(|d| d == day),
            "Weekday" => (1..=5).contains(&day),
            "Weekend" => day == 0 || day == 6,
            name => crate::jellyfin::import::DAYS.iter().position(|d| *d == name).is_some_and(|d| d == day as usize),
        };
        days && hour >= s.start_hour && hour <= s.end_hour
    })
}

/// Jellyfin's `IPBasedAccessValidationMiddleware`: a remote address gets 403 while remote access is off, or when the
/// remote filter (an allow list, or a block list) refuses it.
#[laravel::http::middleware]
pub async fn network(request: laravel::http::Request, next: laravel::http::Next) -> laravel::Result<laravel::http::Response> {
    let ip = request.ip();
    if !private(ip) {
        let net = dashboard::network_settings().await?;
        if !remote_allowed(ip, &net) && !local(ip).await? {
            return Err(laravel::abort(403));
        }
    }
    Ok(next.run(request).await)
}

fn remote_allowed(ip: IpAddr, net: &serde_json::Value) -> bool {
    if net["EnableRemoteAccess"].as_bool() == Some(false) {
        return false;
    }
    let filter: Vec<&str> = net["RemoteIPFilter"].as_array().into_iter().flatten().filter_map(|s| s.as_str()).collect();
    filter.is_empty() || filter.iter().any(|s| within(ip, s)) != net["IsRemoteIPFilterBlacklist"].as_bool().unwrap_or(false)
}

type Stamp = Option<(std::time::SystemTime, u64)>;

/// The sections read, by file, with the date and size they were read at.
static SAVED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, (Stamp, serde_json::Value)>>> = std::sync::LazyLock::new(Default::default);

/// A dashboard section as saved, parsed again only when its file changes: some callers ask on every request, and the
/// worker sees what the web process writes.
pub(crate) fn saved(key: &str) -> serde_json::Value {
    // Inside the application, its own `local` disk; at boot, before it exists, the environment.
    let root = match laravel::context::Context::current().map(|_| laravel::config()) {
        Some(config) => match config.filesystems.disks.get("local") {
            Some(laravel::config::filesystems::DiskConfig::Local(local)) => local.root.clone(),
            _ => return Default::default(),
        },
        None => std::env::var("LOCAL_DISK_ROOT").unwrap_or_else(|_| "storage/app/private".into()).into(),
    };
    let file = root.join(format!("jellyfin/configuration/{key}.json"));
    let stamp: Stamp = std::fs::metadata(&file).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
    if let Some((_, known)) = SAVED.lock().unwrap().get(&file).filter(|(at, _)| *at == stamp) {
        return known.clone();
    }
    let value: serde_json::Value = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    SAVED.lock().unwrap().insert(file, (stamp, value.clone()));
    value
}

/// The dashboard's `KnownProxies`, trusted for `X-Forwarded-For` besides the local networks.
pub fn known_proxies() -> Vec<String> {
    saved("network")["KnownProxies"].as_array().into_iter().flatten().filter_map(|s| s.as_str()).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect()
}

/// The dashboard's `CorsHosts` when they name origins; `*` (the default) allows any.
pub fn cors_hosts() -> Option<Vec<String>> {
    let hosts: Vec<String> = saved("system")["CorsHosts"].as_array().into_iter().flatten().filter_map(|s| s.as_str()).map(str::to_owned).collect();
    Some(hosts).filter(|h| !h.is_empty() && !h.iter().any(|h| h == "*"))
}

/// The item a stream serves. Like Jellyfin, streams open without a token (players fetch the URL as given), but a
/// token's user is held to its libraries and its playback permission.
pub async fn playable(request: &laravel::http::Request, id: laravel::str::Uuid) -> laravel::Result<Item> {
    use laravel::auth::RequestGuard;
    let mut item = match crate::jellyfin::auth::DeviceTokens.user(request).await? {
        Some(user) if !user.policy.as_ref().is_none_or(|p| p.enable_media_playback) => return Err(laravel::abort(403)),
        Some(user) => crate::jellyfin::api::items::find_visible(id, &user).await?,
        None => Item::query().find(id).await?,
    }
    .ok_or_else(|| laravel::abort(404))?;
    item.load(Item::media).await?;
    Ok(item)
}

/// Why `user` may not use the server from `ip` now, as Jellyfin refuses it; `None` when it may.
pub async fn refusal(user: &User, ip: IpAddr) -> laravel::Result<Option<&'static str>> {
    if user.is_disabled {
        return Ok(Some("disabled"));
    }
    let policy = user.policy.clone().unwrap_or_default();
    if !policy.enable_remote_access && !local(ip).await? {
        return Ok(Some("remote access"));
    }
    if !user.is_admin && !scheduled(&policy.access_schedules, laravel::now().timestamp()) {
        return Ok(Some("schedule"));
    }
    Ok(None)
}

/// What the login page says for a refusal.
pub fn message(reason: &str) -> &'static str {
    match reason {
        "disabled" => "Ce compte est désactivé. Contactez votre administrateur.",
        "remote access" => "Ce compte n'est pas autorisé à se connecter hors du réseau local.",
        _ => "Ce compte n'est pas autorisé à se connecter à cette heure.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subnets_match_by_prefix() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        assert!(within(ip("100.64.3.4"), "100.64.0.0/10"));
        assert!(!within(ip("100.128.0.1"), "100.64.0.0/10"));
        assert!(within(ip("203.0.113.7"), "203.0.113.7"));
        assert!(within(ip("2001:db8::1"), "2001:db8::/32"));
        assert!(!within(ip("2001:db9::1"), "2001:db8::/32"));
        assert!(within(ip("::ffff:192.0.2.1"), "192.0.2.0/24"));
        assert!(within(ip("8.8.8.8"), "0.0.0.0/0"));
    }

    #[test]
    fn the_remote_filter_allows_or_blocks() {
        let ip = |s: &str| s.parse::<IpAddr>().unwrap();
        let net = |s: &str| serde_json::from_str::<serde_json::Value>(s).unwrap();
        assert!(remote_allowed(ip("8.8.8.8"), &net("{}")));
        assert!(!remote_allowed(ip("8.8.8.8"), &net(r#"{"EnableRemoteAccess":false}"#)));
        assert!(remote_allowed(ip("8.8.8.8"), &net(r#"{"RemoteIPFilter":["8.8.0.0/16"]}"#)));
        assert!(!remote_allowed(ip("9.9.9.9"), &net(r#"{"RemoteIPFilter":["8.8.0.0/16"]}"#)));
        assert!(!remote_allowed(ip("8.8.8.8"), &net(r#"{"RemoteIPFilter":["8.8.0.0/16"],"IsRemoteIPFilterBlacklist":true}"#)));
        assert!(remote_allowed(ip("9.9.9.9"), &net(r#"{"RemoteIPFilter":["8.8.0.0/16"],"IsRemoteIPFilterBlacklist":true}"#)));
    }

    #[test]
    fn schedules_follow_the_local_day_and_hour() {
        let at = |s: &str| s.parse::<laravel::time::civil::DateTime>().unwrap().to_zoned_datetime(TimeZone::system()).unwrap().timestamp();
        let window = |day: &str, start: f64, end: f64| AccessSchedule { day_of_week: day.into(), start_hour: start, end_hour: end, ..Default::default() };
        // 2026-12-07 is a Monday.
        let monday = at("2026-12-07T10:30:00");
        assert!(scheduled(&[], monday));
        assert!(scheduled(&[window("Monday", 10.0, 11.0)], monday));
        assert!(!scheduled(&[window("Monday", 10.75, 11.0)], monday));
        assert!(scheduled(&[window("Weekday", 0.0, 24.0)], monday));
        assert!(!scheduled(&[window("Weekend", 0.0, 24.0)], monday));
        assert!(scheduled(&[window("Everyday", 10.0, 10.5)], monday));
        assert!(scheduled(&[window("Weekend", 0.0, 24.0)], at("2026-12-06T23:00:00")));
        assert!(!scheduled(&[window("Sunday", 0.0, 24.0)], monday));
    }
}
