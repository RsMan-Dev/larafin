//! Peak bitrates of a Matroska file, read from its Cues index without decoding anything.
//!
//! A cue point is a (time, byte position of its cluster) pair, so the bytes between two points over the time between
//! them is the bitrate of that stretch; the peak over a window is the best such stretch of at least the window. The index
//! is read by `larafin-matroska`, which reads no packet, and the Cues at most `MAX_CUES` bytes. Other containers, and
//! files whose index is missing, too large or malformed, have no peaks.

mod peaks;

pub use peaks::{Peaks, peaks_cached, read_blocking};
