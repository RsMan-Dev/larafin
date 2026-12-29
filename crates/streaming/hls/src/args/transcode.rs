//! The transcoded runs: ffmpeg's arguments for a transcode cut on the copy's key frames, for one that goes on past its
//! segments, and for the progressive one.

use std::ffi::OsString;
use std::path::Path;

use super::audio::{audio, audio_start};
use super::source::{audio_input, input};
use super::video::video_out;
use crate::hls::{Cut, Plan};

/// ffmpeg's arguments for a `keyed` transcode from segment `from` to the end of the file, in MPEG-TS: the copy's playlist
/// taken over at a lower bitrate. It starts on the same key frame as the copy (`-noaccurate_seek`), forces a key frame on
/// each later cut and splits there with the segment muxer, so that each segment spans what the copy's did.
pub(crate) fn cut_run(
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
        "-progress",
        "pipe:1",
        "-stats_period",
        "0.1",
        "-nostats",
        "-copyts",
        "-start_at_zero",
        "-noaccurate_seek",
    ]
    .map(OsString::from)
    .into();
    args.extend(plan.video.input().into_iter().map(OsString::from));
    args.extend(["-ss".into(), format!("{:.6}", cut.seek).into()]);
    input(&mut args, file);
    audio_input(&mut args, file, cut.start);
    video_out(&mut args, file, plan)?;
    args.extend([
        "-threads".into(),
        plan.video.threads().to_string().into(),
        "-max_muxing_queue_size".into(),
        "2048".into(),
    ]);
    // The key frames forced on the frame at each later cut, on the run's timeline (`-copyts`), asked half a frame early: the
    // encoder may place a frame that much before its time in the index, and the one before is a whole frame away. ffmpeg
    // moves one entry per frame: the list starts past the run's first frame. No other key frame (`placed_keyframes`).
    let hair = plan.fps.filter(|&fps| fps > 0.0).map_or(0.002, |fps| 0.5 / fps);
    let later: Vec<&Cut> = cuts.iter().skip(first + 1).collect();
    if !later.is_empty() {
        let at: Vec<String> = later.iter().map(|c| format!("{:.4}", c.start - hair)).collect();
        args.extend(["-force_key_frames:0".into(), at.join(",").into()]);
    }
    args.extend(plan.video.placed_keyframes().into_iter().map(OsString::from));
    // The frames keep their own times. On ffmpeg's grid of whole frames a key frame moves by up to half of one, and the sound,
    // split on it, repeated or lost a packet where another run takes over.
    if plan.video.encoder == "libx264" {
        args.extend(["-enc_time_base:v", "1:90000", "-fps_mode:v", "vfr"].map(OsString::from));
    }
    audio(&mut args, plan, audio_start(plan, cut.start), None, true);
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
    // The segment muxer counts from the run's first packet, which an encoded run puts a frame or so off the copy's: each
    // split is asked halfway from the cut before, the only key frame past it being the cut's own.
    let times: Vec<String> = cuts[first..]
        .windows(2)
        .map(|pair| format!("{:.4}", (pair[0].start + pair[1].start) / 2.0 - cut.start - cut.lead))
        .collect();
    args.extend(
        [
            "-f",
            "segment",
            "-segment_format",
            "mpegts",
            "-segment_format_options",
            "avoid_negative_ts=disabled",
        ]
        .map(OsString::from),
    );
    args.extend(["-segment_start_number".into(), from.to_string().into()]);
    if !times.is_empty() {
        args.extend(["-segment_times".into(), times.join(",").into()]);
    }
    args.push(format!("{}/%d.{}", files.dir.display(), files.ext).into());
    Ok(args)
}

/// ffmpeg's arguments for a transcoded run from segment `from` to the end of the file, writing its HLS segments into
/// `files`: one encoding serves the player and the segments past it, as Jellyfin's `TranscodeManager`.
pub(crate) fn continuous(
    ffmpeg: &str,
    file: &Path,
    plan: &Plan,
    cuts: &[Cut],
    from: i64,
    files: &crate::job::Files,
) -> laravel::Result<Vec<OsString>> {
    let cut = &cuts[usize::try_from(from).unwrap_or_default()];
    let length = plan.segment_ms as f64 / 1000.0;
    // The progress on stdout, every 100 ms, is what `speed` reads to know the run's speed; nothing else goes to stdout.
    let mut args: Vec<OsString> = [
        ffmpeg,
        "-nostdin",
        "-v",
        "error",
        "-progress",
        "pipe:1",
        "-stats_period",
        "0.1",
        "-nostats",
        "-copyts",
        "-start_at_zero",
    ]
    .map(OsString::from)
    .into();
    args.extend(plan.video.input().into_iter().map(OsString::from));
    args.extend(["-ss".into(), format!("{:.6}", cut.seek).into()]);
    input(&mut args, file);
    audio_input(&mut args, file, cut.start);
    video_out(&mut args, file, plan)?;
    args.extend([
        "-threads".into(),
        plan.video.threads().to_string().into(),
        "-max_muxing_queue_size".into(),
        "2048".into(),
    ]);
    args.extend(plan.video.keyframes(length, plan.fps).into_iter().map(OsString::from));
    if plan.hevc && plan.fmp4 {
        args.extend(["-tag:v".into(), "hvc1".into()]);
    }
    audio(&mut args, plan, audio_start(plan, cut.start), None, true);
    // No chapter track nor tags, as Jellyfin: the mp4 muxer adds the chapters as a third track, timed from zero, and an
    // init segment differing from one run to the next.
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
    let (length, from) = (length.to_string(), from.to_string());
    let segments = format!("{}/%d.{}", files.dir.display(), files.ext);
    let playlist = format!("{}/job.m3u8", files.dir.display());
    let kind = if plan.fmp4 { "fmp4" } else { "mpegts" };
    let mut add = |list: &[&str]| args.extend(list.iter().map(OsString::from));
    if plan.m2ts {
        add(&["-mpegts_m2ts_mode", "1"]);
    }
    add(&[
        "-f",
        "hls",
        "-max_delay",
        "5000000",
        "-hls_time",
        &length,
        "-hls_segment_type",
        kind,
        "-start_number",
        &from,
        "-hls_segment_filename",
        &segments,
        "-hls_playlist_type",
        "vod",
        "-hls_list_size",
        "0",
        "-hls_flags",
        "temp_file",
    ]);
    if plan.fmp4 {
        add(&[
            // As the encoder's own fMP4: one second later.
            "-output_ts_offset",
            "1",
            "-hls_fmp4_init_filename",
            "-1.mp4",
            "-hls_segment_options",
            "movflags=+frag_discont+skip_sidx",
        ]);
    } else {
        // The child muxer has its own setting: left to it, a run from 0:00, whose first dts is negative (B-frames), was
        // shifted whole by 83 ms, and its audio overlapped the next run's.
        add(&["-hls_segment_options", "avoid_negative_ts=disabled"]);
    }
    add(&[playlist.as_str()]);
    Ok(args)
}

/// The progressive transcode of `file` from `start` seconds, to stdout as `container` (`mp4`, `ts`, else Matroska).
pub(crate) fn progressive(ffmpeg: &str, file: &Path, plan: &Plan, start: f64, container: &str) -> laravel::Result<Vec<OsString>> {
    let mut args: Vec<OsString> = [ffmpeg, "-nostdin", "-v", "error"].map(OsString::from).into();
    args.extend(plan.video.input().into_iter().map(OsString::from));
    if start > 0.0 {
        args.extend(["-ss".into(), format!("{start:.6}").into()]);
    }
    input(&mut args, file);
    video_out(&mut args, file, plan)?;
    // The seek made `start` the zero of the timestamps: nothing is left to cut. Cut at `start` again, the sound was missing for
    // as long, and the picture waited for it.
    audio(&mut args, plan, 0.0, None, false);
    let muxer: &[&str] = match container {
        "mp4" => &["-f", "mp4", "-movflags", "frag_keyframe+empty_moov"],
        "ts" => &["-f", "mpegts"],
        _ => &["-f", "matroska"],
    };
    args.extend(muxer.iter().copied().map(OsString::from));
    args.push("pipe:1".into());
    Ok(args)
}
