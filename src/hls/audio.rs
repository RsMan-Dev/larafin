//! Audio alone, for players that stream a video's sound or a song through HLS.

use std::path::Path;

use laravel::prelude::*;
use laravel::process::Process;
use laravel::storage;
use laravel::str::Uuid;

use super::{CACHED_SEGMENT_LIMIT, MAKING, SEGMENT_SECONDS, segment::purge, turn::turn};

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
        args.extend([
            "-t".into(),
            SEGMENT_SECONDS.to_string(),
            "-output_ts_offset".into(),
            start.clone(),
        ]);
    }
    args.extend(["-vn", "-c:a", codec, "-ac", "2", "-b:a", "160k", "-f", muxer, "pipe:1"].map(str::to_owned));
    Ok(Process::new(args)
        .timeout(10.minutes())
        .run()
        .await?
        .ensure_successful()?
        .output_bytes()
        .to_vec())
}

/// Segment `n` of the audio of `file` as `format` (see `encode_audio`), kept under `hls-cache/` with the video segments.
pub async fn audio_segment(ffmpeg: &str, file: &Path, item: Uuid, n: u32, format: &str) -> laravel::Result<Vec<u8>> {
    let cache = storage::disk("local")?;
    let key = format!("hls-cache/{}/audio-{SEGMENT_SECONDS}s/{n}.{format}", item.simple());
    let _making = turn(&MAKING, key.clone()).await;
    if cache.exists(&key).await? {
        return Ok(cache.get_with_limit(&key, CACHED_SEGMENT_LIMIT).await?.to_vec());
    }
    let bytes = encode_audio(ffmpeg, file, format, Some(n)).await?;
    cache.put(&key, bytes.clone()).await?;
    purge(&cache).await?;
    Ok(bytes)
}
