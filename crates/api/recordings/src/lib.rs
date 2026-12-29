//! api/recordings

mod provider;
mod recording_folders;
mod recordings;
mod routes;
mod series_timer_form;
mod series_timer_resource;
mod series_timers;
mod timer_resource;
mod timers;

pub use provider::RecordingsServiceProvider;
pub use recording_folders::{folders, group, groups};
pub use recordings::{destroy_recording, recording, recordings, stream};
pub use series_timer_form::timer_defaults;
pub use series_timers::{cancel_series_timer, series_timer, series_timers, store_series_timer, update_series_timer};
pub use timers::{cancel_timer, store_timer, timer, timers, update_timer};
