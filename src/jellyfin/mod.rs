//! Adapter for the Jellyfin HTTP API, import and export. The domain does not depend on it.
pub mod access;
pub mod api;
pub mod auth;
pub mod base_item;
pub mod base_url;
pub mod case;
pub mod client;
pub mod device_profile;
pub mod discovery;
pub mod dlna;
pub mod episode_order;
pub mod errors;
pub mod export;
pub mod import;
pub mod item_attributes;
pub mod live_tv;
pub mod local_metadata;
pub use crate::models::name_id;
pub mod password;
pub mod configuration;
pub mod defaults;
pub mod media;
pub mod media_stream;
pub mod resources;
pub mod response_time;
pub mod tracks;
pub mod routes;
pub mod shape;
pub mod scoped;
pub mod sorting;
pub mod socket;
pub mod stream_decision;
pub mod strings;
pub mod syncplay;

/// Version reported to clients; they gate features on it.
pub const VERSION: &str = "12.4.0";
