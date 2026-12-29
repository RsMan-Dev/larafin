//! Video as HLS for players that cannot read the file: a VOD playlist, each segment made by ffmpeg on request, the video
//! copied between key frames when the client takes it as stored, else encoded as Jellyfin's `EncodingHelper` asks.

mod bitrate;
mod boundaries;
mod codecs;
mod output;
mod planner;
mod probe;
mod settings;
mod vod;
#[cfg(test)]
pub(crate) mod fixtures;

pub use codecs::text;
pub use output::Output;
pub use probe::{indexed, keyframes};
pub use vod::playlist;

pub(crate) use bitrate::{ceiling, scale_bitrate, video_bitrate};
pub(crate) use boundaries::{cuts, runtime_of};
pub(crate) use planner::{Cut, HARDWARE_FAILED, Plan, in_place, plan, plan_view};
pub(crate) use probe::{CACHED_SEGMENT_LIMIT, stamp};
pub(crate) use settings::{planned, uncapped};
#[cfg(test)]
pub(crate) use settings::planned_media;
