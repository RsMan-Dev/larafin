//! Video as HLS for players that cannot read the file: a fixed VOD playlist, each segment encoded by ffmpeg on request.

use std::path::Path;

use laravel::prelude::*;
use laravel::process::Process;

pub const SEGMENT_SECONDS: u32 = 6;

/// A VOD playlist covering `runtime` seconds; `segment(n)` is the URL of segment `n`.
pub fn playlist(runtime: f64, segment: impl Fn(u32) -> String) -> String {
    let count = (runtime / f64::from(SEGMENT_SECONDS)).ceil().max(1.0) as u32;
    let mut out = format!("#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-PLAYLIST-TYPE:VOD\n#EXT-X-TARGETDURATION:{SEGMENT_SECONDS}\n#EXT-X-MEDIA-SEQUENCE:0\n");
    for n in 0..count {
        let length = (runtime - f64::from(n * SEGMENT_SECONDS)).clamp(0.1, f64::from(SEGMENT_SECONDS));
        out += &format!("#EXTINF:{length:.3},\n{}\n", segment(n));
    }
    out + "#EXT-X-ENDLIST\n"
}

/// Segment `n` of `file` as MPEG-TS: H.264 up to 1080p with image subtitle stream `burn` drawn on it,
/// stereo AAC from stream `audio` (else the first), timestamps on the file's timeline.
// shortcut: every segment is re-encoded on request, no cache; add one under storage if CPU becomes the limit.
pub async fn segment(ffmpeg: &str, file: &Path, n: u32, audio: Option<u32>, burn: Option<u32>) -> laravel::Result<Vec<u8>> {
    let start = (n * SEGMENT_SECONDS).to_string();
    let length = SEGMENT_SECONDS.to_string();
    let audio = audio.map_or("0:a:0?".to_owned(), |i| format!("0:{i}"));
    let video = "scale=-2:'min(1080,ih)',format=yuv420p";
    let video = burn.map_or(format!("[0:v:0]{video}[v]"), |i| format!("[0:v:0][0:{i}]overlay,{video}[v]"));
    let mut args: Vec<&std::ffi::OsStr> = Vec::new();
    for arg in [ffmpeg, "-nostdin", "-v", "error", "-ss", &start, "-i"] {
        args.push(arg.as_ref());
    }
    args.push(file.as_os_str());
    for arg in [
        "-t", &length, "-filter_complex", &video, "-map", "[v]", "-map", &audio, "-c:v", "libx264", "-preset", "veryfast", "-bf", "0",
        "-crf", "23", "-c:a", "aac", "-ac", "2", "-b:a", "160k", "-output_ts_offset", &start, "-muxdelay", "0", "-f", "mpegts", "pipe:1",
    ] {
        args.push(arg.as_ref());
    }
    let result = Process::new(args).timeout(2.minutes()).run().await?.ensure_successful()?;
    Ok(result.output_bytes().to_vec())
}

/// Text subtitles as `format` (vtt, srt or ass): stream `index` of `file`, or the whole file when it is an external one.
pub async fn subtitles(ffmpeg: &str, file: &Path, index: Option<u32>, format: &str) -> laravel::Result<Vec<u8>> {
    let muxer = match format {
        "vtt" => "webvtt",
        "srt" | "ass" => format,
        _ => return Err(laravel::abort(404)),
    };
    let map = index.map(|i| format!("0:{i}"));
    let mut args: Vec<&std::ffi::OsStr> = vec![ffmpeg.as_ref(), "-nostdin".as_ref(), "-v".as_ref(), "error".as_ref(), "-i".as_ref(), file.as_os_str()];
    if let Some(map) = &map {
        args.extend([std::ffi::OsStr::new("-map"), std::ffi::OsStr::new(map)]);
    }
    args.extend(["-f", muxer, "pipe:1"].map(std::ffi::OsStr::new));
    // shortcut: one full read of the file per track; extract every text track in one pass if several get asked often.
    let result = Process::new(args).timeout(10.minutes()).run().await?.ensure_successful()?;
    Ok(result.output_bytes().to_vec())
}

#[cfg(test)]
mod tests {
    #[test]
    fn playlist_covers_the_runtime() {
        let list = super::playlist(13.5, |n| format!("{n}.ts"));
        assert_eq!(list.matches("#EXTINF").count(), 3);
        assert!(list.contains("#EXTINF:1.500,\n2.ts\n#EXT-X-ENDLIST"));
    }
}
