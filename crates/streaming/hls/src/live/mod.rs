//! The encoder without restarts (`crates/streaming/encoder`): one process per playback, whose rate, picture size and audio change at a
//! segment boundary on a command, where `job` restarts ffmpeg. It takes every copied video, in MPEG-TS or fMP4, and the H.264
//! streams it can make, in software or on a card (`Setting::of`); a copied H.264 one in MPEG-TS turns into an encoding, and back,
//! in the same process; anything else, and any failure, goes to `job`. Off when the program is not configured.
//!
//! A higher rate is a command: the segments already made are served as they are, and the ABR waits for the new rate to be
//! served before it decides again (`settling`). A lower rate is a command too: the few segments already made at the higher one
//! are served while the player's reserve pays for them; only when it does not does the run start again.

mod exchange;
mod process;
mod registry;
mod run;
mod segments;
mod setting;
mod spec;
mod timing;

pub(crate) use registry::Runs;
pub(crate) use segments::segment;
pub(crate) use setting::Setting;
pub(crate) use spec::Spec;
