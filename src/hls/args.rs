//! ffmpeg's arguments for HLS segments: a continuous run writing its segments to a folder, copied or transcoded.

use std::ffi::OsString;
use std::path::Path;

use super::{Cut, Plan, job, text};

/// ffmpeg's arguments for a copied video from segment `from` to the end of the file: one run cut by the segment muxer
/// at the planned key frames, so that each segment starts on the key frame the playlist names and none is lost between two.
pub(super) fn copy_run(
    ffmpeg: &str,
    file: &Path,
    plan: &Plan,
    cuts: &[Cut],
    from: i64,
    files: &job::Files,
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
    args.extend([
        "-ss".into(),
        format!("{:.6}", cut.seek).into(),
        "-i".into(),
        file.into(),
    ]);
    args.extend(["-map".into(), plan.video_map.clone().into(), "-c:v".into(), "copy".into()]);
    if plan.hevc && plan.fmp4 {
        args.extend(["-tag:v".into(), "hvc1".into()]);
    }
    audio(&mut args, plan, cut.start, None);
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

/// ffmpeg's arguments for a transcoded run from segment `from` to the end of the file, writing its HLS segments into
/// `files`: one encoding serves the player and the segments past it, as Jellyfin's `TranscodeManager`.
pub(super) fn continuous(
    ffmpeg: &str,
    file: &Path,
    plan: &Plan,
    cuts: &[Cut],
    from: i64,
    files: &job::Files,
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
    args.extend([
        "-ss".into(),
        format!("{:.6}", cut.seek).into(),
        "-i".into(),
        file.into(),
    ]);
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
    audio(&mut args, plan, cut.start, None);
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
            "-hls_fmp4_init_filename",
            "-1.mp4",
            "-hls_segment_options",
            "movflags=+frag_discont+skip_sidx",
        ]);
    }
    add(&[playlist.as_str()]);
    Ok(args)
}

/// The progressive transcode of `file` from `start` seconds, to stdout as `container` (`mp4`, `ts`, else Matroska).
pub(super) fn progressive(ffmpeg: &str, file: &Path, plan: &Plan, start: f64, container: &str) -> laravel::Result<Vec<OsString>> {
    let mut args: Vec<OsString> = [ffmpeg, "-nostdin", "-v", "error"].map(OsString::from).into();
    args.extend(plan.video.input().into_iter().map(OsString::from));
    if start > 0.0 {
        args.extend(["-ss".into(), format!("{start:.6}").into()]);
    }
    args.extend(["-i".into(), file.into()]);
    video_out(&mut args, file, plan)?;
    audio(&mut args, plan, start, None);
    let muxer: &[&str] = match container {
        "mp4" => &["-f", "mp4", "-movflags", "frag_keyframe+empty_moov"],
        "ts" => &["-f", "mpegts"],
        _ => &["-f", "matroska"],
    };
    args.extend(muxer.iter().copied().map(OsString::from));
    args.push("pipe:1".into());
    Ok(args)
}

/// The transcoded video as `[v]`: the filter chain, then the encoder's settings.
fn video_out(args: &mut Vec<OsString>, file: &Path, plan: &Plan) -> laravel::Result<()> {
    args.extend([
        "-filter_complex".into(),
        video_filter(file, plan)?.into(),
        "-map".into(),
        "[v]".into(),
    ]);
    args.extend(plan.video.output(plan.video_bitrate).into_iter().map(OsString::from));
    Ok(())
}

/// The audio of `plan`, from `start` on and to `end` in a segment: copied packets are dropped by time, encoded ones trimmed.
fn audio(args: &mut Vec<OsString>, plan: &Plan, start: f64, end: Option<f64>) {
    let mut add = |list: &[&str]| args.extend(list.iter().map(OsString::from));
    add(&["-map", &plan.audio_map]);
    let (from, to) = (format!("{start:.6}"), end.map(|e| format!("{e:.6}")));
    match plan.audio_codec {
        // Copied packets are whole: those ending before the segment are dropped by time, the one that spans its start stays.
        None => {
            let past = to.map_or(String::new(), |to| format!("+gte(pts*tb\\,{to})"));
            add(&[
                "-c:a",
                "copy",
                "-bsf:a",
                &format!("noise=drop=lt((pts+duration)*tb\\,{from}){past}"),
            ]);
        }
        Some(codec) => {
            add(&["-c:a", codec]);
            if let Some(channels) = plan.channels {
                add(&["-ac", &channels.to_string()]);
            }
            if let Some(rate) = plan.audio_bitrate {
                add(&["-b:a", &rate.to_string()]);
            }
            if let Some(rate) = plan.sample_rate {
                add(&["-ar", &rate.to_string()]);
            }
            if plan.audio.is_some() {
                let until = to.map_or(String::new(), |to| format!(":end={to}"));
                add(&["-af", &format!("atrim=start={from}{until}")]);
            }
        }
    }
}

/// The video chain: no larger than asked, tone mapped, in 8-bit 4:2:0, then the burnt subtitle track, then the upload.
fn video_filter(file: &Path, plan: &Plan) -> laravel::Result<String> {
    let size = |v: Option<i64>, source: &str| v.map_or(source.to_owned(), |v| v.to_string());
    let scale = plan.video.chain(&size(plan.width, "iw"), &size(plan.height, "ih"), plan.exact);
    let upload = plan.video.upload();
    let input = format!("[{}]", plan.video_map);
    Ok(match &plan.burn {
        None => format!("{input}{scale}{upload}[v]"),
        // As Jellyfin: the pictures stretched to the scaled video, a DVD's 720x576 canvas over 1080p included.
        Some((track, _)) if !text(track) => format!(
            "{input}{scale}[base];[0:{}][base]scale2ref=w=rw:h=rh[sub][main];[main][sub]overlay=eof_action=pass:repeatlast=0{upload}[v]",
            track.index.unwrap_or_default()
        ),
        Some((track, rank)) => {
            let (path, rank) = match track.path.as_deref().filter(|_| track.is_external) {
                Some(path) if track.uploaded => (crate::models::disk_file("local", path)?, String::new()),
                Some(path) => (crate::models::media_file(path)?, String::new()),
                None => (file.to_owned(), format!(":si={rank}")),
            };
            // A path in an option value in a filtergraph: escaped for each level. libass reads the fonts the file carries.
            let path = escape(&escape(&path.to_string_lossy(), "\\':"), "\\'[],;");
            format!("{input}{scale},subtitles=filename={path}{rank}{upload}[v]")
        }
    })
}

fn escape(value: &str, special: &str) -> String {
    value
        .chars()
        .flat_map(|c| special.contains(c).then_some('\\').into_iter().chain([c]))
        .collect()
}
