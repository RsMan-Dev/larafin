//! Text subtitles: SubRip cues read, cut to a start and an end, and written as WebVTT, SRT or ASS.

mod ass;
mod cues;
mod srt;
mod vtt;

pub use cues::{cut_events, cut_text};
pub use srt::{TrackEvent, track_events};
pub use vtt::{from_srt, vtt_time_map};
