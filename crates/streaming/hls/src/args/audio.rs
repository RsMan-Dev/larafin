//! The sound of a run: its codec, where it starts, and the frame grid that keeps consecutive runs from a hole or an overlap.

use std::ffi::OsString;

use crate::hls::Plan;

/// The audio of `plan`, from `start` on and to `end` in a segment: copied packets are dropped by time, encoded ones trimmed.
/// `segment`: the run goes on past this segment, which the muxer splits on a key frame. Its audio then starts at the key
/// frame's dts (`audio_start`): a copied packet is dropped by its pts, so that the packets from the dts on are kept, and an
/// encoded track starts on its frame grid (`grid_start`), so that its frames abut the run before's.
pub(crate) fn audio(args: &mut Vec<OsString>, plan: &Plan, start: f64, end: Option<f64>, segment: bool) {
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
pub(crate) fn audio_start(plan: &Plan, start: f64) -> f64 {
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
