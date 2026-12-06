use laravel::model::{HasMany, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::Program;

/// A channel of a tuner. `guide_id` is the guide channel mapped by hand; `tvg_id` is the id the tuner's playlist gives.
#[larafin_macros::extend_serialize]
#[model(table = "channels")]
#[serde(rename_all = "PascalCase")]
pub struct Channel {
    #[serde(serialize_with = "crate::jellyfin::resources::id")]
    pub id: Uuid,
    #[serde(skip_serializing)]
    pub tuner_host_id: Uuid,
    #[serde(skip_serializing)]
    pub stream_url: String,
    #[serde(skip_serializing)]
    pub tvg_id: Option<String>,
    #[serde(skip_serializing)]
    pub guide_id: Option<String>,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    #[serde(skip_serializing)]
    pub logo: Option<String>,
    #[serde(skip_serializing)]
    pub group_title: Option<String>,
    #[serde(skip_serializing)]
    pub created_at: Timestamp,
    #[serde(skip_serializing)]
    pub updated_at: Timestamp,

    #[has_many]
    #[serde(skip)]
    pub programs: HasMany<Program>,
}
