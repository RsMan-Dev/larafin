//! ffmpeg's arguments for HLS segments: one cut piped out, or a continuous run writing its segments to a folder.

use std::ffi::OsString;
use std::path::Path;

use super::{Cut, Plan, job, text};

/// ffmpeg's arguments for `cut` of a copied video, or of a transcoded one kept to the cut's end: timestamps kept from
/// the file so that segments made apart play as one stream.
pub(super) fn command(ffmpeg: &str, file: &Path, plan: &Plan, cut: &Cut) -> laravel::Result<Vec<OsString>> {
    let time = |t: f64| format!("{t:.6}");
    let mut args: Vec<OsString> = [ffmpeg, "-nostdin", "-v", "error", "-copyts", "-start_at_zero"]
        .map(OsString::from)
        .into();
    if plan.copy_video {
        args.push("-noaccurate_seek".into());
    } else {
        args.extend(plan.video.input().into_iter().map(OsString::from));
    }
    args.extend([
        "-ss".into(),
        time(cut.seek).into(),
        "-i".into(),
        file.into(),
        "-to".into(),
        time(cut.end).into(),
    ]);
    if plan.copy_video {
        // The seek lands on the segment's key frame; the packets up to the next segment's are kept, counted.
        let mut add = |list: &[&str]| args.extend(list.iter().map(OsString::from));
        add(&[
            "-map",
            "0:v:0",
            "-c:v",
            "copy",
            "-bsf:v",
            &format!("noise=drop=gte(n\\,{})", cut.packets),
        ]);
    } else {
        video_out(&mut args, file, plan)?;
    }
    if plan.hevc && plan.fmp4 {
        args.extend(["-tag:v".into(), "hvc1".into()]);
    }
    audio(&mut args, plan, cut.start, Some(cut.end));
    // No chapter track nor tags, as Jellyfin: the mp4 muxer adds the chapters as a third track, timed from zero, and an
    // init segment differing from one run to the next.
    args.extend(["-avoid_negative_ts", "disabled", "-map_metadata", "-1", "-map_chapters", "-1"].map(OsString::from));
    if plan.fmp4 {
        args.extend(
            [
                "-f",
                "mp4",
                "-movflags",
                "+frag_keyframe+empty_moov+default_base_moof+frag_discont+skip_sidx",
                "pipe:1",
            ]
            .map(OsString::from),
        );
    } else {
        args.extend(["-f", "mpegts", "pipe:1"].map(OsString::from));
    }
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
    let mut args: Vec<OsString> = [ffmpeg, "-nostdin", "-v", "error", "-copyts", "-start_at_zero"]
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
    args.extend(["-avoid_negative_ts", "disabled", "-map_metadata", "-1", "-map_chapters", "-1"].map(OsString::from));
    let (length, from) = (length.to_string(), from.to_string());
    let segments = format!("{}/%d.{}", files.dir.display(), files.ext);
    let playlist = format!("{}/job.m3u8", files.dir.display());
    let kind = if plan.fmp4 { "fmp4" } else { "mpegts" };
    let mut add = |list: &[&str]| args.extend(list.iter().map(OsString::from));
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
        // Copied packets are whole: those of the segments around are dropped by time.
        None => {
            let past = to.map_or(String::new(), |to| format!("+gte(pts*tb\\,{to})"));
            add(&[
                "-c:a",
                "copy",
                "-bsf:a",
                &format!("noise=drop=lt(pts*tb\\,{from}){past}"),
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
    let scale = plan.video.chain(&size(plan.width, "iw"), &size(plan.height, "ih"));
    let upload = plan.video.upload();
    Ok(match &plan.burn {
        None => format!("[0:v:0]{scale}{upload}[v]"),
        // As Jellyfin: the pictures stretched to the scaled video, a DVD's 720x576 canvas over 1080p included.
        Some((track, _)) if !text(track) => format!(
            "[0:v:0]{scale}[base];[0:{}][base]scale2ref=w=rw:h=rh[sub][main];[main][sub]overlay=eof_action=pass:repeatlast=0{upload}[v]",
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
            format!("[0:v:0]{scale},subtitles=filename={path}{rank}{upload}[v]")
        }
    })
}

fn escape(value: &str, special: &str) -> String {
    value
        .chars()
        .flat_map(|c| special.contains(c).then_some('\\').into_iter().chain([c]))
        .collect()
}
