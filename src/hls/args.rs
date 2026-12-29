//! ffmpeg's arguments for HLS segments: a continuous run writing its segments to a folder, copied or transcoded.

use std::ffi::OsString;
use std::path::Path;

use super::{Cut, Plan, job, text};
use crate::models::MediaStream;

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

/// ffmpeg's arguments for a `keyed` transcode from segment `from` to the end of the file, in MPEG-TS: the copy's playlist
/// taken over at a lower bitrate. It starts on the same key frame as the copy (`-noaccurate_seek`), forces a key frame on
/// each later cut and splits there with the segment muxer, so that each segment spans what the copy's did.
pub(super) fn cut_run(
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
pub(super) fn progressive(ffmpeg: &str, file: &Path, plan: &Plan, start: f64, container: &str) -> laravel::Result<Vec<OsString>> {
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
/// `segment`: the run goes on past this segment, which the muxer splits on a key frame. Its audio then starts at the key
/// frame's dts (`audio_start`): a copied packet is dropped by its pts, so that the packets from the dts on are kept, and an
/// encoded track starts on its frame grid (`grid_start`), so that its frames abut the run before's.
fn audio(args: &mut Vec<OsString>, plan: &Plan, start: f64, end: Option<f64>, segment: bool) {
    let mut add = |list: &[&str]| args.extend(list.iter().map(OsString::from));
    // A segment run reads its audio from its own input (`audio_input`).
    let map = if segment { plan.audio_map.replacen("0:", "1:", 1) } else { plan.audio_map.clone() };
    add(&["-map", &map]);
    let start = match plan.audio_codec {
        Some(_) if segment => grid_start(plan, start),
        _ => start,
    };
    let (from, to) = (format!("{start:.6}"), end.map(|e| format!("{e:.6}")));
    match plan.audio_codec {
        // Copied packets are whole: those ending before the segment are dropped by time, the one that spans its start stays.
        // A segment of a run that goes on drops by pts: the packets before the key frame's dts belong to the segment before.
        None => {
            let past = to.map_or(String::new(), |to| format!("+gte(pts*tb\\,{to})"));
            let before = if segment {
                format!("lt(pts*tb\\,{from})")
            } else {
                format!("lt((pts+duration)*tb\\,{from})")
            };
            add(&["-c:a", "copy", "-bsf:a", &format!("noise=drop={before}{past}")]);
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

/// Where the audio of a segment starts, `start` being its key frame: the key frame's dts, which the muxer splits on, lies
/// the encoder's reorder delay before its pts, so the audio from there on is the new segment's. Zero for the first one.
fn audio_start(plan: &Plan, start: f64) -> f64 {
    (start - reorder_delay(plan)).max(0.0)
}

/// How far a key frame's dts lies before its pts: two frames for libx264 with its B-frames, measured at `veryfast`, where the
/// preset `ultrafast` has none. Zero for the other encoders, whose settings name no B-frames, for fMP4 and for an unknown
/// frame rate. shortcut: the presets other than `veryfast` are not measured; their B-frame counts differ.
fn reorder_delay(plan: &Plan) -> f64 {
    let args = plan.video.output(None);
    let preset = args.iter().position(|a| a == "-preset").and_then(|i| args.get(i + 1)).map_or("", String::as_str);
    match plan.fps {
        Some(fps) if !plan.fmp4 && plan.video.encoder == "libx264" && preset != "ultrafast" && fps > 0.0 => 2.0 / fps,
        _ => 0.0,
    }
}

/// The file again as the second input, read from a second before the segment, for its audio: ffmpeg drops what lies before an
/// input's seek point, and the segment's audio starts before its key frame (`audio_start`). On one input each new run lost
/// 60-100 ms of sound, on which a home cinema receiver resets.
fn audio_input(args: &mut Vec<OsString>, file: &Path, start: f64) {
    // No seek near the film's start: one to 0 lands on the first key frame, and drops the sound a late picture has before it.
    if start > 1.0 {
        args.extend(["-ss".into(), format!("{:.6}", start - 1.0).into()]);
    }
    input(args, file);
}

/// `file` as an input.
fn input(args: &mut Vec<OsString>, file: &Path) {
    args.extend(crate::scan::disc::opening(file).iter().map(OsString::from));
    args.extend(["-i".into(), file.into()]);
}

/// The samples an encoder puts before the first one it is given: its first packet is that much early. Measured with
/// ffmpeg 7.1 (the first packet's pts against the trim's start, 48 kHz): AAC 1024, E-AC-3 256, libmp3lame 1105, libopus 312.
fn priming(codec: &str) -> f64 {
    match codec {
        "ac3" | "eac3" => 256.0,
        "aac" => 1024.0,
        "libmp3lame" => 1105.0,
        "libopus" => 312.0,
        _ => 0.0,
    }
}

/// The first point at or after `start` on the frame grid of an encoded track, which counts from the source's first sample.
/// Consecutive runs start on this grid, so their frames abut with neither a hole nor an overlap; the encoder's `priming` is
/// made up for, so that its packets fall on the grid of a copied track too. The frame: AC-3 and E-AC-3
/// 1536 samples, AAC 1024, libmp3lame 1152, libopus 960 (the encoder's names, as `plan.audio_codec` holds them). Other
/// codecs keep `start`.
fn grid_start(plan: &Plan, start: f64) -> f64 {
    let frame = match plan.audio_codec {
        Some("ac3" | "eac3") => 1536.0,
        Some("aac") => 1024.0,
        Some("libmp3lame") => 1152.0,
        Some("libopus") => 960.0,
        _ => return start,
    };
    let rate = plan.sample_rate.or(plan.audio.as_ref().and_then(|a| a.sample_rate)).unwrap_or(48_000) as f64;
    // The epsilon keeps a point that is on the grid already, but for a rounding error, from moving on by a frame.
    (((start * rate / frame - 1e-6).ceil().max(0.0)) * frame + plan.audio_codec.map_or(0.0, priming)) / rate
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
        Some((track, rank)) => format!("{input}{scale},{}{upload}[v]", drawn(file, track, *rank)?),
    })
}

/// The filter that draws the text `track` of `file`, the `rank`th of its subtitles, on the scaled picture.
pub(super) fn drawn(file: &Path, track: &MediaStream, rank: usize) -> laravel::Result<String> {
    let (path, rank) = match track.path.as_deref().filter(|_| track.is_external) {
        Some(path) if track.uploaded => (crate::models::disk_file("local", path)?, String::new()),
        Some(path) => (crate::models::media_file(path)?, String::new()),
        None => (file.to_owned(), format!(":si={rank}")),
    };
    // A path in an option value in a filtergraph: escaped for each level. libass reads the fonts the file carries.
    let path = escape(&escape(&path.to_string_lossy(), "\\':"), "\\'[],;");
    Ok(format!("subtitles=filename={path}{rank}"))
}

fn escape(value: &str, special: &str) -> String {
    value
        .chars()
        .flat_map(|c| special.contains(c).then_some('\\').into_iter().chain([c]))
        .collect()
}
