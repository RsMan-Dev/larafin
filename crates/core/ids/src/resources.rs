//! Ids and the date Jellyfin writes for an unknown one: the forms a request sends them in.

use laravel::str::Uuid;

/// Jellyfin sends ids with or without dashes, in any case.
pub fn parse_id(id: &str) -> Option<Uuid> {
    Uuid::parse_str(id).ok()
}

/// A comma-separated list of ids; the entries that are not ids are left out.
pub fn csv_ids(s: &str) -> Vec<Uuid> {
    s.split(',').filter_map(parse_id).collect()
}

/// Jellyfin's DateTime.MinValue, sent where a date is unknown or never set.
pub const NEVER: &str = "0001-01-01T00:00:00.0000000Z";
