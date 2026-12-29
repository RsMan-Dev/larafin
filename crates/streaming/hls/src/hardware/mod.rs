//! The video encoder, its device arguments, filter chain and settings, as Jellyfin's `EncodingHelper` picks them from
//! the `encoding` section of `/System/Configuration`; HDR is tone mapped to SDR (BT.709) by what this ffmpeg offers.

mod caps;
mod devices;
mod filters;
#[cfg(test)]
mod fixtures;
mod keyframes;
mod options;
mod output;
mod video;

pub(crate) use caps::{Caps, caps};
pub(crate) use keyframes::X264_HLS;
pub(crate) use options::{Options, options};
pub(crate) use video::Video;
