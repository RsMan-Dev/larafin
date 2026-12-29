//! The link of each device: what the server knows of it, and the caps that keep its streams within it.
//!
//! The link a stream crosses: a playback that falls behind real time while it plays says its link is slower than the
//! stream. What came through, less a 30 % margin, caps the device's streams: the next ones at once (PlaybackInfo), and
//! the one it plays on its next segment, a copy in MPEG-TS turning into a transcode cut on the same key frames. The
//! stream's rate is learnt from PlaybackInfo, else from the segments served. Between those caps, `abr` picks the rung
//! each stream runs at from the player's reserve and the throughput of its segments (`limit`).

mod abr;
mod aliases;
mod caps;
mod cuts;
mod direct;
mod links;
mod provider;
mod reserve;
mod sending;
mod share;
mod size;
mod verdict;
mod video_rate;
mod watch;

pub use links::Links;
pub use provider::LinkServiceProvider;
pub use verdict::Verdict;
