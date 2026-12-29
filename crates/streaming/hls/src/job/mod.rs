//! One ffmpeg per transcoded stream, as Jellyfin's `TranscodeManager`: it writes the segments ahead of the player into
//! the segment cache, is restarted for a segment behind it or too far ahead, paused when far ahead if throttling is
//! on, and stopped by the player, by its playback session ending, or after a minute without a request.

mod made;
mod owner;
mod request;
mod run;
mod state;
mod stop;
mod watch;

pub use owner::Owner;
pub use state::{active, encoding_behind, touch};
pub use stop::stop;
pub(crate) use made::{Files, Made};
pub(crate) use request::segment;
pub(crate) use state::Jobs;
