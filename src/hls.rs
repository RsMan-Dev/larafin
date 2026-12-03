//! Video as HLS for players that cannot read the file: a fixed VOD playlist, each segment encoded by ffmpeg on request.

use std::ffi::OsStr;
use std::path::Path;

use laravel::cache;
use laravel::prelude::*;
use laravel::process::Process;
use laravel::storage::{self, Disk};
use laravel::stream::TryStreamExt;
use laravel::str::Uuid;

use crate::config::transcoding::Transcoding;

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
/// stereo AAC from stream `audio` (else the first), timestamps on the file's timeline. Kept under `hls-cache/`.
pub async fn segment(ffmpeg: &str, file: &Path, item: Uuid, n: u32, audio: Option<u32>, burn: Option<u32>) -> laravel::Result<Vec<u8>> {
    let cache = storage::disk("local")?;
    let key = format!("hls-cache/{}/a{}-s{}/{n}.ts", item.simple(), stream_key(audio), stream_key(burn));
    if cache.exists(&key).await? {
        return Ok(cache.get(&key).await?.to_vec());
    }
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
    let bytes = result.output_bytes().to_vec();
    cache.put(&key, bytes.clone()).await?;
    purge(&cache).await?;
    Ok(bytes)
}

/// Audio of `file` as `format` (ts, aac, mp3 or opus), stereo, video dropped: segment `segment` of the timeline when
/// given, else the whole file. Not cached here.
pub async fn encode_audio(ffmpeg: &str, file: &Path, format: &str, segment: Option<u32>) -> laravel::Result<Vec<u8>> {
    let (codec, muxer) = match format {
        "ts" => ("aac", "mpegts"),
        "aac" => ("aac", "adts"),
        "mp3" => ("libmp3lame", "mp3"),
        "opus" => ("libopus", "ogg"),
        _ => return Err(laravel::abort(404)),
    };
    let mut args: Vec<String> = vec![ffmpeg.into(), "-nostdin".into(), "-v".into(), "error".into()];
    let start = segment.map(|n| (n * SEGMENT_SECONDS).to_string());
    if let Some(start) = &start {
        args.extend(["-ss".into(), start.clone()]);
    }
    args.extend(["-i".into(), file.display().to_string()]);
    if let Some(start) = &start {
        args.extend(["-t".into(), SEGMENT_SECONDS.to_string(), "-output_ts_offset".into(), start.clone()]);
    }
    args.extend(["-vn", "-c:a", codec, "-ac", "2", "-b:a", "160k", "-f", muxer, "pipe:1"].map(str::to_owned));
    Ok(Process::new(args).timeout(10.minutes()).run().await?.ensure_successful()?.output_bytes().to_vec())
}

/// Segment `n` of the audio of `file` as `format` (see `encode_audio`), kept under `hls-cache/` with the video segments.
pub async fn audio_segment(ffmpeg: &str, file: &Path, item: Uuid, n: u32, format: &str) -> laravel::Result<Vec<u8>> {
    let cache = storage::disk("local")?;
    let key = format!("hls-cache/{}/audio/{n}.{format}", item.simple());
    if cache.exists(&key).await? {
        return Ok(cache.get(&key).await?.to_vec());
    }
    let bytes = encode_audio(ffmpeg, file, format, Some(n)).await?;
    cache.put(&key, bytes.clone()).await?;
    purge(&cache).await?;
    Ok(bytes)
}

/// Text subtitles as `format` (vtt, srt or ass): stream `index` of `file`, or the whole file when it is an external one.
/// An embedded track comes with every text stream in `texts` from one read of `file`, then is served from the cache.
pub async fn subtitles(ffmpeg: &str, file: &Path, item: Uuid, index: Option<u32>, texts: &[u32], format: &str) -> laravel::Result<Vec<u8>> {
    let muxer = match format {
        "vtt" => "webvtt",
        "srt" | "ass" => format,
        _ => return Err(laravel::abort(404)),
    };
    let Some(index) = index else {
        let mut args: Vec<&std::ffi::OsStr> = vec![ffmpeg.as_ref(), "-nostdin".as_ref(), "-v".as_ref(), "error".as_ref(), "-i".as_ref(), file.as_os_str()];
        args.extend(["-f", muxer, "pipe:1"].map(std::ffi::OsStr::new));
        let result = Process::new(args).timeout(10.minutes()).run().await?.ensure_successful()?;
        return Ok(result.output_bytes().to_vec());
    };
    let cache = storage::disk("local")?;
    if !cache.exists(&subtitle_key(item, index, format)).await? {
        let mut tracks = texts.to_vec();
        if !tracks.contains(&index) {
            tracks.push(index);
        }
        extract(ffmpeg, file, muxer, format, &tracks, &cache, item).await?;
    }
    Ok(cache.get(&subtitle_key(item, index, format)).await?.to_vec())
}

/// One ffmpeg run writing each track to its own file in a temporary directory, then moved to the cache.
async fn extract(ffmpeg: &str, file: &Path, muxer: &str, format: &str, tracks: &[u32], cache: &Disk, item: Uuid) -> laravel::Result<()> {
    let dir = std::env::temp_dir().join(format!("larafin-subtitles-{}", laravel::str::uuid().simple()));
    std::fs::create_dir_all(&dir)?;
    let outs: Vec<(String, String)> = tracks.iter().map(|t| (format!("0:{t}"), dir.join(format!("{t}.{format}")).display().to_string())).collect();
    let mut args: Vec<&std::ffi::OsStr> = vec![ffmpeg.as_ref(), "-nostdin".as_ref(), "-v".as_ref(), "error".as_ref(), "-i".as_ref(), file.as_os_str()];
    for (map, out) in &outs {
        args.extend([OsStr::new("-map"), OsStr::new(map), OsStr::new("-f"), OsStr::new(muxer), OsStr::new(out)]);
    }
    let result = async {
        Process::new(args).timeout(10.minutes()).run().await?.ensure_successful()?;
        for (track, (_, out)) in tracks.iter().zip(&outs) {
            cache.put(&subtitle_key(item, *track, format), std::fs::read(out)?).await?;
        }
        laravel::Result::Ok(())
    }
    .await;
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// Drops the oldest cached files while `hls-cache/` is over `hls_cache_max_bytes`; runs at most once a minute.
async fn purge(cache: &Disk) -> laravel::Result<()> {
    if !cache::add("hls:purge", true, 1.minutes()).await? {
        return Ok(());
    }
    let max = laravel::config().section::<Transcoding>().hls_cache_max_bytes;
    let paths: Vec<String> = cache.all_files("hls-cache").try_collect().await?;
    let mut entries = Vec::new();
    let mut total = 0;
    for path in paths {
        let size = cache.size(&path).await?;
        total += size;
        entries.push((cache.last_modified(&path).await?, size, path));
    }
    entries.sort();
    for (_, size, path) in entries {
        if total <= max {
            break;
        }
        cache.delete(&path).await?;
        total -= size;
    }
    Ok(())
}

fn subtitle_key(item: Uuid, track: u32, format: &str) -> String {
    format!("hls-cache/{}/subtitles/{track}.{format}", item.simple())
}

fn stream_key(stream: Option<u32>) -> String {
    stream.map_or("-".to_owned(), |i| i.to_string())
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
