//! Jellyfin's shapes for a media file and its tracks, and the pure helpers that write them.

mod display;
#[cfg(test)]
mod fixtures;
mod language;
mod list;
mod source;
mod stream;

pub use display::stream_labels;
pub use language::{LANGUAGES, english_name, terminology_code};
pub use list::csv;
pub use source::{MediaAttachmentJson, MediaSourceJson};
pub use stream::{MediaStreamJson, opt_f32};
