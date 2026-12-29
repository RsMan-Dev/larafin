//! Jellyfin's values as ours: ticks as seconds, its dates and `a|b|c` lists, and paths under the media root.

use laravel::time::Timestamp;
use laravel::time::civil::Date;

const TICKS: f64 = 10_000_000.0;

/// A path under `JELLYFIN_MEDIA_ROOT`, without that prefix; other paths are not kept.
pub(crate) fn media_rel(path: &str) -> Option<&str> {
    path.strip_prefix(&larafin_db::name_id::media_root())?.strip_prefix('/')
}

pub(crate) fn secs(ticks: i64) -> f64 {
    ticks as f64 / TICKS
}

/// Jellyfin writes UTC dates as `2025-12-20 14:46:43.5205865`.
pub(crate) fn instant(text: &str) -> Option<Timestamp> {
    format!("{}Z", text.replace(' ', "T")).parse().ok()
}

pub(crate) fn created(text: Option<&str>) -> Timestamp {
    text.and_then(instant).unwrap_or_else(now)
}

pub(crate) fn now() -> Timestamp {
    laravel::now().timestamp()
}

pub(crate) fn date(text: &str) -> Option<Date> {
    text.get(..10)?.parse().ok()
}

/// `a|b|c` as a JSON array, `null` when empty.
pub(crate) fn list(text: Option<String>) -> Option<Vec<String>> {
    let items: Vec<String> = text?.split('|').filter(|s| !s.is_empty()).map(str::to_owned).collect();
    (!items.is_empty()).then_some(items)
}
