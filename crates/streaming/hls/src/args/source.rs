//! The input files of a run: the file itself, and a second input read from a second before the segment, for its sound.

use std::ffi::OsString;
use std::path::Path;

/// The file again as the second input, read from a second before the segment, for its audio: ffmpeg drops what lies before an
/// input's seek point, and the segment's audio starts before its key frame (`audio_start`). On one input each new run lost
/// 60-100 ms of sound, on which a home cinema receiver resets.
pub(crate) fn audio_input(args: &mut Vec<OsString>, file: &Path, start: f64) {
    // No seek near the film's start: one to 0 lands on the first key frame, and drops the sound a late picture has before it.
    if start > 1.0 {
        args.extend(["-ss".into(), format!("{:.6}", start - 1.0).into()]);
    }
    input(args, file);
}

/// `file` as an input.
pub(crate) fn input(args: &mut Vec<OsString>, file: &Path) {
    args.extend(larafin_disc::opening(file).iter().map(OsString::from));
    args.extend(["-i".into(), file.into()]);
}
