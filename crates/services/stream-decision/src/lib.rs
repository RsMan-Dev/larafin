//! Jellyfin's stream decision for a video: direct play, direct stream or transcode against the client's device profile,
//! the subtitle delivery, and the URL the client opens.

mod audio;
mod capabilities;
mod codecs;
mod conditions;
mod containers;
mod decide;
mod plan;
mod profile;
mod reasons;
mod subtitles;
mod url;
mod video;
#[cfg(test)]
mod fixtures;

pub use capabilities::capabilities;
pub use codecs::supports;
pub use containers::contains_container;
pub use decide::{HLS_AUDIO_MP4, HLS_AUDIO_TS, decide};
pub use plan::{Choice, Method, Plan};
pub use profile::{DeviceProfile, DirectPlayProfile, ProfileCondition, TranscodingProfile};
pub use reasons::reason_names;
pub use subtitles::{SubtitleProfile, subtitle_profile};
