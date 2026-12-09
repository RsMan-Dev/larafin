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

/// Jellyfin stores these ratings as float32, so 7.272 is sent as 7.272 and not as its f64 widening.
pub fn opt_f32<S: Serializer>(value: &Option<f64>, serializer: S) -> Result<S::Ok, S::Error> {
    match value {
        Some(v) => serializer.serialize_f32(*v as f32),
        None => serializer.serialize_none(),
    }
}

/// A date as Jellyfin writes it: midnight UTC.
pub fn day<S: Serializer>(date: &Option<laravel::time::civil::Date>, serializer: S) -> Result<S::Ok, S::Error> {
    match date {
        Some(date) => serializer.collect_str(&format_args!("{date}T00:00:00.0000000Z")),
        None => serializer.serialize_none(),
    }
}
