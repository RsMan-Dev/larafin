use laravel::model::{HasMany, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::Program;

/// A channel of a tuner. `guide_id` is the guide channel mapped by hand; `tvg_id` is the id the tuner's playlist gives.
#[model(table = "channels")]
pub struct Channel {
    pub id: Uuid,
    pub tuner_host_id: Uuid,
    pub stream_url: String,
    pub tvg_id: Option<String>,
    pub guide_id: Option<String>,
    pub name: String,
    pub number: Option<String>,
    pub logo: Option<String>,
    pub group_title: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub programs: HasMany<Program>,
}
