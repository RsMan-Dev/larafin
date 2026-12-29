//! Audio tracks: the file as stored, a transcode when the client cannot read it, and HLS segments of the track.

mod options;
mod provider;
mod routes;
mod segments;
mod stored;
mod stream;
mod universal;

pub use provider::AudioServiceProvider;
pub use segments::{legacy_segment, segment};
pub use stream::{stream, stream_as};
pub use universal::universal;
