//! ffmpeg's arguments for HLS segments: a continuous run writing its segments to a folder, copied or transcoded.

mod audio;
mod copy;
mod source;
mod transcode;
mod video;

pub(crate) use copy::copy_run;
pub(crate) use transcode::{continuous, cut_run, progressive};
pub(crate) use video::drawn;
