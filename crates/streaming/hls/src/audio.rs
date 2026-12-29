//! Audio alone, for players that stream a video's sound or a song through HLS.

use std::path::Path;

use laravel::prelude::*;
use laravel::process::Process;
use laravel::storage;
use laravel::str::Uuid;

use crate::hls::CACHED_SEGMENT_LIMIT;
use crate::job::Jobs;
use crate::segment::purge;
use larafin_abr::SEGMENT_SECONDS;
use larafin_turns::turn;

/// The source's audio limits a transcode follows; unknown values leave ffmpeg's defaults. `copy` remuxes the codec as it is.
#[derive(Default)]
pub struct Options {
    pub input_channels: Option<i64>,
    pub max_channels: Option<i64>,
    pub bit_rate: Option<i64>,
    pub sample_rate: Option<i64>,
    pub copy: bool,
}

/// Jellyfin's GetNumAudioChannelsParam: the input capped by the request, then by the encoder (2 for mp3, 8 otherwise).
pub(crate) fn channels(options: &Options, format: &str) -> Option<i64> {
    let input = options.input_channels.filter(|c| *c > 0)?;
    let limit = if format == "mp3" { 2 } else { 8 };
    Some(options.max_channels.map_or(input, |m| input.min(m)).min(limit))
}

/// Jellyfin's GetAudioBitrateParam: the requested bit rate (none is unlimited) capped by the output's channels.
pub(crate) fn bit_rate(options: &Options, output: Option<i64>) -> i64 {
    let (input, output) = (options.input_channels.unwrap_or(0), output.unwrap_or(0));
    let cap = if input >= 6 && (output == 0 || output >= 6) {
        640_000
    } else if input > 0 && output > 0 {
        output * 128_000
    } else if input > 0 {
        input * 128_000
    } else {
        384_000
    };
    options.bit_rate.unwrap_or(i64::MAX).min(cap)
}

/// Audio of `file` as `format` (ts, aac, mp3, opus, flac or webm), video dropped: segment `segment` of the timeline when
/// given, else the whole file. Not cached here.
pub async fn encode_audio(ffmpeg: &str, file: &Path, format: &str, segment: Option<u32>, options: &Options) -> laravel::Result<Vec<u8>> {
    let (codec, muxer) = match format {
        "ts" => ("aac", "mpegts"),
        "aac" => ("aac", "adts"),
        "mp3" => ("libmp3lame", "mp3"),
        "opus" => ("libopus", "ogg"),
        "flac" => ("flac", "flac"),
        "webm" => ("libopus", "webm"),
        "m4a" | "mp4" => ("aac", "mp4"),
        _ => return Err(laravel::abort(404)),
    };
    let mut args: Vec<String> = vec![ffmpeg.into(), "-nostdin".into(), "-v".into(), "error".into()];
    let start = segment.map(|n| (n * SEGMENT_SECONDS).to_string());
    if let Some(start) = &start {
        args.extend(["-ss".into(), start.clone()]);
    }
    args.extend(larafin_disc::opening(file).iter().map(|a| a.to_string()));
    args.extend(["-i".into(), file.display().to_string()]);
    if let Some(start) = &start {
        args.extend([
            "-t".into(),
            SEGMENT_SECONDS.to_string(),
            "-output_ts_offset".into(),
            start.clone(),
        ]);
    }
    let channels = channels(options, format);
    args.extend(["-vn".to_owned(), "-c:a".into(), if options.copy { "copy".into() } else { codec.to_owned() }]);
    if !options.copy {
        args.extend(["-b:a".to_owned(), bit_rate(options, channels).to_string()]);
        if let Some(channels) = channels {
            args.extend(["-ac".to_owned(), channels.to_string()]);
        }
        if let Some(rate) = options.sample_rate {
            args.extend(["-ar".to_owned(), rate.to_string()]);
        }
    }
    // As Jellyfin's progressive mp4: a pipe cannot seek back to write the index, so the moov comes first.
    if muxer == "mp4" {
        args.extend(["-movflags".to_owned(), "empty_moov+delay_moov".into()]);
    }
    args.extend(["-f".into(), muxer.into(), "pipe:1".into()]);
    Ok(Process::new(args)
        .timeout(10.minutes())
        .run()
        .await?
        .ensure_successful()?
        .output_bytes()
        .to_vec())
}

/// Segment `n` of the audio of `file` as `format` (see `encode_audio`), kept under `hls-cache/` with the video segments;
/// the key holds the output's channels, bit rate and sample rate, so each set of options has its own segments.
pub async fn audio_segment(ffmpeg: &str, file: &Path, item: Uuid, n: u32, format: &str, options: &Options) -> laravel::Result<Vec<u8>> {
    let cache = storage::disk("local")?;
    let channels = channels(options, format);
    let tag = format!("{}c-{}b-{}hz", channels.unwrap_or(0), bit_rate(options, channels), options.sample_rate.unwrap_or(0));
    let key = format!("hls-cache/{}/audio-{SEGMENT_SECONDS}s-{tag}/{n}.{format}", item.simple());
    let making = laravel::resolve::<Jobs>().await?.making.clone();
    let _making = turn(&making, key.clone()).await;
    if cache.exists(&key).await? {
        return Ok(cache.get_with_limit(&key, CACHED_SEGMENT_LIMIT).await?.to_vec());
    }
    let bytes = encode_audio(ffmpeg, file, format, Some(n), options).await?;
    cache.put(&key, bytes.clone()).await?;
    purge(&cache).await?;
    Ok(bytes)
}
