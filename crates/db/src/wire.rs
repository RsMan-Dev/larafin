//! Serializers that write our models in Jellyfin's wire format.

use laravel::str::Uuid;
use serde::Serializer;

/// Jellyfin writes ids without dashes.
pub fn id<S: Serializer>(id: &Uuid, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(&id.simple())
}

pub fn opt_id<S: Serializer>(id: &Option<Uuid>, serializer: S) -> Result<S::Ok, S::Error> {
    match id {
        Some(id) => serializer.collect_str(&id.simple()),
        None => serializer.serialize_none(),
    }
}

/// The float32 rating of Jellyfin's wire format: one definition, in the media source's shapes.
pub use larafin_media_source::opt_f32;

/// A date as Jellyfin writes it: midnight UTC.
pub(crate) fn day<S: Serializer>(date: &Option<laravel::time::civil::Date>, serializer: S) -> Result<S::Ok, S::Error> {
    match date {
        Some(date) => serializer.collect_str(&format_args!("{date}T00:00:00.0000000Z")),
        None => serializer.serialize_none(),
    }
}
