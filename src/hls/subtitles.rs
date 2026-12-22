//! Text subtitles extracted from a media file and kept in the segment cache.

use std::ffi::OsStr;
use std::path::Path;

use crate::prelude::*;
use laravel::process::Process;
use laravel::storage::{self, Disk};
use laravel::str::Uuid;

use super::vtt;

/// ffmpeg's muxer for a subtitle format of the URL; as Jellyfin, "subrip" is "srt".
pub(super) fn muxer_of(format: &str) -> Option<&str> {
    match format {
        "vtt" => Some("webvtt"),
        "srt" | "ass" => Some(format),
        "ssa" => Some("ass"),
        "sup" => Some("sup"),
        "subrip" => Some("srt"),
        _ => None,
    }
}

/// Text subtitles as `format` (vtt, srt or ass): stream `index` of `file`, or the whole file when it is an external one.
/// An embedded track comes with every text stream in `texts` from one read of `file`, then is served from the cache.
pub async fn subtitles(
    ffmpeg: &str,
    file: &Path,
    item: Uuid,
    index: Option<u32>,
    texts: &[u32],
    format: &str,
) -> laravel::Result<Vec<u8>> {
    if format == "vtt" {
        let srt = Box::pin(subtitles(ffmpeg, file, item, index, texts, "srt")).await?;
        return Ok(vtt::from_srt(&String::from_utf8_lossy(&srt)).into_bytes());
    }
    let muxer = muxer_of(format).or_abort(404)?;
    let Some(index) = index else {
        let mut args: Vec<&std::ffi::OsStr> = vec![
            ffmpeg.as_ref(),
            "-nostdin".as_ref(),
            "-v".as_ref(),
            "error".as_ref(),
            "-i".as_ref(),
            file.as_os_str(),
        ];
        args.extend(copy_of(muxer).iter().map(OsStr::new));
        args.extend(["-f", muxer, "pipe:1"].map(OsStr::new));
        let result = Process::new(args)
            .timeout(10.minutes())
            .run()
            .await?
            .ensure_successful()?;
        return Ok(result.output_bytes().to_vec());
    };
    let key = track(ffmpeg, file, item, index, texts, format).await?;
    // A PGS track holds pictures: tens of megabytes, over the disk's default read limit.
    Ok(storage::disk("local")?
        .get_with_limit(&key, super::CACHED_SEGMENT_LIMIT)
        .await?
        .to_vec())
}

/// The cache key of embedded track `index` as `format`, extracted first if needed; the key holds the file's size and
/// date, so a replaced file is read again. Concurrent requests wait for one ffmpeg run.
pub async fn track(
    ffmpeg: &str,
    file: &Path,
    item: Uuid,
    index: u32,
    texts: &[u32],
    format: &str,
) -> laravel::Result<String> {
    let muxer = muxer_of(format).or_abort(404)?;
    let cache = storage::disk("local")?;
    let stamp = super::stamp(file).await;
    let key = subtitle_key(item, &stamp, index, format);
    if cache.exists(&key).await? {
        return Ok(key);
    }
    // Detached: a client that gives up (a Chromecast after 30 s) drops this request, but the run must go on, or each
    // retry would start the minutes-long pass again. A retry waits on the lock and finds the cache filled.
    let (ffmpeg, file) = (ffmpeg.to_string(), file.to_path_buf());
    let (texts, muxer, format) = (texts.to_vec(), muxer.to_string(), format.to_string());
    let filled = key.clone();
    laravel::task::spawn(async move {
        let cache = storage::disk("local")?;
        let lock = laravel::cache::lock(&format!("subtitles-{}-{stamp}-{format}", item.simple()), 10.minutes())?;
        lock.block(10.minutes())
            .get(|| async {
                if cache.exists(&filled).await? {
                    return Ok(());
                }
                let mut tracks = texts.clone();
                if !tracks.contains(&index) {
                    tracks.push(index);
                }
                extract(&ffmpeg, &file, &muxer, &format, &tracks, &cache, |t| {
                    subtitle_key(item, &stamp, t, &format)
                })
                .await
            })
            .await
    })
    .await??;
    Ok(key)
}

/// One ffmpeg run writing each track to its own file in a temporary directory, then moved to the cache.
async fn extract(
    ffmpeg: &str,
    file: &Path,
    muxer: &str,
    format: &str,
    tracks: &[u32],
    cache: &Disk,
    key: impl Fn(u32) -> String,
) -> laravel::Result<()> {
    let dir = std::env::temp_dir().join(format!("larafin-subtitles-{}", laravel::str::uuid().simple()));
    tokio::fs::create_dir_all(&dir).await?;
    let _gone = Gone(dir.clone());
    let outs: Vec<(String, String)> = tracks
        .iter()
        .map(|t| {
            (
                format!("0:{t}"),
                dir.join(format!("{t}.{format}")).display().to_string(),
            )
        })
        .collect();
    let mut args: Vec<&std::ffi::OsStr> = vec![
        ffmpeg.as_ref(),
        "-nostdin".as_ref(),
        "-v".as_ref(),
        "error".as_ref(),
        "-i".as_ref(),
        file.as_os_str(),
    ];
    for (map, out) in &outs {
        args.extend([OsStr::new("-map"), OsStr::new(map)]);
        args.extend(copy_of(muxer).iter().map(OsStr::new));
        args.extend([OsStr::new("-f"), OsStr::new(muxer), OsStr::new(out)]);
    }
    Process::new(args)
        .timeout(10.minutes())
        .run()
        .await?
        .ensure_successful()?;
    for (track, (_, out)) in tracks.iter().zip(&outs) {
        cache.put(&key(*track), tokio::fs::read(out).await?).await?;
    }
    Ok(())
}

/// Removes the temporary file or directory however the extraction ends, a request dropped mid-run included.
pub(crate) struct Gone(pub(crate) std::path::PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0).or_else(|_| std::fs::remove_file(&self.0));
    }
}

/// ffmpeg has no PGS encoder: a sup track is copied as it is, text tracks are converted.
fn copy_of(muxer: &str) -> &'static [&'static str] {
    if muxer == "sup" { &["-c", "copy"] } else { &[] }
}

fn subtitle_key(item: Uuid, stamp: &str, track: u32, format: &str) -> String {
    format!("hls-cache/{}/subtitles/{stamp}-{track}.{format}", item.simple())
}
