//! The copied run: ffmpeg's arguments for a copied video, cut into segments by the segment muxer.

use std::ffi::OsString;
use std::path::Path;

use super::audio::{audio, audio_start};
use super::source::{audio_input, input};
use crate::hls::{Cut, Plan};

/// ffmpeg's arguments for a copied video from segment `from` to the end of the file: one run cut by the segment muxer
/// at the planned key frames, so that each segment starts on the key frame the playlist names and none is lost between two.
pub(crate) fn copy_run(
    ffmpeg: &str,
    file: &Path,
    plan: &Plan,
    cuts: &[Cut],
    from: i64,
    files: &crate::job::Files,
) -> laravel::Result<Vec<OsString>> {
    let first = usize::try_from(from).unwrap_or_default();
    let cut = &cuts[first];
    let mut args: Vec<OsString> = [
        ffmpeg,
        "-nostdin",
        "-v",
        "error",
        "-copyts",
        "-start_at_zero",
        "-noaccurate_seek",
    ]
    .map(OsString::from)
    .into();
    args.extend(["-ss".into(), format!("{:.6}", cut.seek).into()]);
    input(&mut args, file);
    // A run that takes over from an encoded one at a higher rate: its sound starts where that one's ends (`audio_start`), before
    // the key frame, so it is read from an input of its own, as in `cut_run`.
    let joined = first > 0 && !plan.fmp4;
    if joined {
        audio_input(&mut args, file, cut.start);
    }
    args.extend(["-map".into(), plan.video_map.clone().into(), "-c:v".into(), "copy".into()]);
    if plan.hevc && plan.fmp4 {
        args.extend(["-tag:v".into(), "hvc1".into()]);
    }
    audio(&mut args, plan, if joined { audio_start(plan, cut.start) } else { cut.start }, None, joined);
    // The segment muxer counts from the pts of the run's first packet (`lead` past a file's start for the first run); half a
    // millisecond, the timestamps' resolution, keeps a rounded time from leaving a key frame to the next segment.
    let hair = 0.0005;
    let times: Vec<String> = cuts
        .iter()
        .skip(first + 1)
        .map(|c| format!("{:.4}", c.start - cut.start - cut.lead - hair))
        .collect();
    args.extend(
        [
            "-avoid_negative_ts",
            "disabled",
            "-map_metadata",
            "-1",
            "-map_chapters",
            "-1",
        ]
        .map(OsString::from),
    );
    if plan.m2ts {
        args.extend(["-mpegts_m2ts_mode".into(), "1".into()]);
    }
    args.extend(
        [
            "-f",
            "segment",
            "-segment_format",
            if plan.fmp4 { "mp4" } else { "mpegts" },
        ]
        .map(OsString::from),
    );
    // Without avoid_negative_ts the child muxer shifts a first run whose first dts is negative (B-frames), overlapping
    // segments 0 and 1. AC-3 and E-AC-3 packets must be parsed before the moov can be written (delay_moov), which adds an
    // edit list shifting video against audio: use_editlist=0. Its first dts then stays negative, and a negative `tfdt` makes
    // Safari drop the video: every fMP4 run moves both streams one second later (same shift in every run, so the segments
    // of a late run still match the first), more than any reordering delay.
    // shortcut: a constant, not the stream's real delay; upgrade if a source reorders more than one second.
    if plan.fmp4 {
        args.extend(["-output_ts_offset", "1"].map(OsString::from));
    }
    let options = if plan.fmp4 {
        "movflags=+frag_keyframe+empty_moov+default_base_moof+frag_discont+skip_sidx+delay_moov:use_editlist=0:avoid_negative_ts=disabled"
    } else {
        "avoid_negative_ts=disabled"
    };
    args.extend(["-segment_format_options", options].map(OsString::from));
    args.extend(["-segment_start_number".into(), from.to_string().into()]);
    if !times.is_empty() {
        args.extend(["-segment_times".into(), times.join(",").into()]);
    }
    args.push(format!("{}/%d.{}", files.dir.display(), files.ext).into());
    Ok(args)
}
