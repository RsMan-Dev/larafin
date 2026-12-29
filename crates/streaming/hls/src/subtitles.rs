//! Text subtitles extracted from a media file and kept in the segment cache.

use std::ffi::OsStr;
use std::path::Path;

use laravel::prelude::*;
use laravel::process::Process;
use laravel::storage::{self, Disk};
use laravel::str::Uuid;

/// ffmpeg's muxer for a subtitle format of the URL; as Jellyfin, "subrip" is "srt".
pub(crate) fn muxer_of(format: &str) -> Option<&str> {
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
        return Ok(larafin_subtitles::from_srt(&String::from_utf8_lossy(&srt)).into_bytes());
    }
    let muxer = muxer_of(format).or_abort(404)?;
    let Some(index) = index else {
        let mut args: Vec<&std::ffi::OsStr> = vec![
            ffmpeg.as_ref(),
            "-nostdin".as_ref(),
            "-v".as_ref(),
            "error".as_ref(),
        ];
        args.extend(larafin_disc::opening(file).iter().chain(&["-i"]).map(OsStr::new));
        args.push(file.as_os_str());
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
        .get_with_limit(&key, crate::hls::CACHED_SEGMENT_LIMIT)
        .await?
        .to_vec())
}

/// The cache key of embedded track `index` as `format`, extracted first if needed; the key holds the file's size and
/// date, so a replaced file is read again. Concurrent requests wait for one ffmpeg run.
///
/// The asked track is extracted first and this returns as soon as it is cached. The file's other text tracks follow in a
/// detached task, under the same lock, so the player never waits for them.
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
    let stamp = crate::hls::stamp(file).await;
    let key = subtitle_key(item, &stamp, index, format);
    if cache.exists(&key).await? {
        return Ok(key);
    }
    // Detached: a client that gives up (a Chromecast after 30 s) drops this request, but the run must go on, or each
    // retry would start the pass again. A retry waits on the lock and finds the cache filled.
    let (ffmpeg, file) = (ffmpeg.to_string(), file.to_path_buf());
    let (muxer, format) = (muxer.to_string(), format.to_string());
    let others: Vec<u32> = texts.iter().copied().filter(|t| *t != index).collect();
    let filled = key.clone();
    let (asked_ffmpeg, asked_file, asked_muxer, asked_format, asked_stamp) =
        (ffmpeg.clone(), file.clone(), muxer.clone(), format.clone(), stamp.clone());
    laravel::task::spawn(async move {
        let cache = storage::disk("local")?;
        let lock = laravel::cache::lock(&format!("subtitles-{}-{stamp}-{format}", item.simple()), 10.minutes())?;
        lock.block(10.minutes())
            .get(|| async {
                if cache.exists(&filled).await? {
                    return Ok(());
                }
                fill(&asked_ffmpeg, &asked_file, &asked_muxer, &asked_format, &[index], Some(index), item, &asked_stamp, &cache, true)
                    .await
            })
            .await?;
        // The other text tracks: read after the asked one, in their own detached task, under the same lock and keys.
        if !others.is_empty() {
            laravel::task::spawn(async move {
                let cache = storage::disk("local")?;
                let lock = laravel::cache::lock(&format!("subtitles-{}-{stamp}-{format}", item.simple()), 10.minutes())?;
                let result = lock
                    .block(10.minutes())
                    .get(|| async {
                        let mut missing = Vec::new();
                        for t in &others {
                            if !cache.exists(&subtitle_key(item, &stamp, *t, &format)).await? {
                                missing.push(*t);
                            }
                        }
                        if missing.is_empty() {
                            return Ok(());
                        }
                        fill(&ffmpeg, &file, &muxer, &format, &missing, None, item, &stamp, &cache, false).await
                    })
                    .await;
                if let Err(error) = result {
                    tracing::warn!(?error, "subtitles: the other text tracks were not read");
                }
                Ok::<(), laravel::Error>(())
            });
        }
        Ok::<(), laravel::Error>(())
    })
    .await??;
    Ok(key)
}

/// The cache key of the embedded track `index` of `file` as it is drawn, when it was read already (`drawn`, `track`).
pub(crate) async fn read_already(file: &Path, item: Uuid, index: u32, ass: bool) -> Option<String> {
    let cache = storage::disk("local").ok()?;
    let stamp = crate::hls::stamp(file).await;
    let text = subtitle_key(item, &stamp, index, if ass { "ass" } else { "srt" });
    // An ASS track without a line is kept without its fonts (`with_fonts`).
    for key in if ass { vec![format!("{text}.mkv"), format!("{text}.empty")] } else { vec![text] } {
        if cache.exists(&key).await.unwrap_or(false) {
            return Some(key);
        }
    }
    None
}

/// The cache key of the embedded ASS track `index` of `file`, with the fonts it carries, in a small Matroska file for libass:
/// from the index in one go, else extracted first (`with_fonts`).
pub(crate) async fn drawn(ffmpeg: &str, file: &Path, item: Uuid, index: u32) -> laravel::Result<String> {
    let cache = storage::disk("local")?;
    let bundle = format!("{}.mkv", subtitle_key(item, &crate::hls::stamp(file).await, index, "ass"));
    if cache.exists(&bundle).await? {
        return Ok(bundle);
    }
    let started = std::time::Instant::now();
    let dir = std::env::temp_dir().join(format!("larafin-subtitles-{}", laravel::str::uuid().simple()));
    tokio::fs::create_dir_all(&dir).await?;
    let _gone = Gone(dir.clone());
    let (excerpt, out) = (dir.join("excerpt.mkv"), dir.join("track.mkv"));
    let (source, to) = (file.to_path_buf(), excerpt.clone());
    let picked = laravel::task::spawn_blocking(move || larafin_matroska::excerpt(&source, &[index], &to, Some(index), true)).await?;
    // A track without a line makes a Matroska file nothing opens.
    if picked.is_some_and(|picked| picked.blocks > 0) {
        let track = format!("0:{index}");
        let mut args: Vec<&OsStr> = vec![ffmpeg.as_ref()];
        args.extend(["-nostdin", "-v", "error", "-i"].map(OsStr::new));
        args.push(excerpt.as_os_str());
        args.extend(["-map", &track, "-map", "0:t?", "-map_chapters", "-1", "-c", "copy"].map(OsStr::new));
        args.push(out.as_os_str());
        if Process::new(args).timeout(1.minutes()).run().await?.successful() {
            cache.put(&bundle, tokio::fs::read(&out).await?).await?;
            tracing::info!(track = index, ms = started.elapsed().as_millis() as u64, "subtitles: read with their fonts from the index");
            return Ok(bundle);
        }
    }
    let key = track(ffmpeg, file, item, index, &[], "ass").await?;
    with_fonts(ffmpeg, file, key).await
}

/// The cache key of the extracted ASS track `key` in a small Matroska file with the fonts `file` carries, which libass reads
/// there. ffmpeg opens `file` for its header alone (`-t`): the fonts are in it.
pub(crate) async fn with_fonts(ffmpeg: &str, file: &Path, key: String) -> laravel::Result<String> {
    let cache = storage::disk("local")?;
    let bundle = format!("{key}.mkv");
    if cache.exists(&bundle).await? {
        return Ok(bundle);
    }
    let track = larafin_db::disk_file("local", &key)?;
    // A track without a line makes a Matroska file nothing opens, and needs no font.
    if !tokio::fs::read(&track).await?.windows(9).any(|w| w == b"Dialogue:") {
        let empty = format!("{key}.empty");
        cache.put(&empty, tokio::fs::read(&track).await?).await?;
        return Ok(empty);
    }
    let dir = std::env::temp_dir().join(format!("larafin-subtitles-{}", laravel::str::uuid().simple()));
    tokio::fs::create_dir_all(&dir).await?;
    let _gone = Gone(dir.clone());
    let out = dir.join("track.mkv");
    let mut args: Vec<&OsStr> = vec![ffmpeg.as_ref()];
    args.extend(["-nostdin", "-v", "error", "-i"].map(OsStr::new));
    args.push(track.as_os_str());
    args.extend(["-t", "0.001", "-i"].map(OsStr::new));
    args.push(file.as_os_str());
    args.extend(["-map", "0:0", "-map", "1:t?", "-map_chapters", "-1", "-c", "copy"].map(OsStr::new));
    args.push(out.as_os_str());
    Process::new(args).timeout(1.minutes()).run().await?.ensure_successful()?;
    cache.put(&bundle, tokio::fs::read(&out).await?).await?;
    Ok(bundle)
}

/// Extracts `wanted` (stream indexes; `required` must pass when given) from `file` into the cache. From the cues when they
/// can be checked; otherwise, for the asked track only, the whole file is read as before. Logs one line.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn fill(
    ffmpeg: &str,
    file: &Path,
    muxer: &str,
    format: &str,
    wanted: &[u32],
    required: Option<u32>,
    item: Uuid,
    stamp: &str,
    cache: &Disk,
    whole_file_if_needed: bool,
) -> laravel::Result<()> {
    let key = |t: u32| subtitle_key(item, stamp, t, format);
    let started = std::time::Instant::now();
    // The cues first: the tracks are read block by block from the index, a few milliseconds per hundred blocks when warm.
    let dir = std::env::temp_dir().join(format!("larafin-subtitles-{}", laravel::str::uuid().simple()));
    tokio::fs::create_dir_all(&dir).await?;
    let _gone = Gone(dir.clone());
    let excerpt = dir.join("excerpt.mkv");
    let (source, out, list) = (file.to_path_buf(), excerpt.clone(), wanted.to_vec());
    let picked = laravel::task::spawn_blocking(move || larafin_matroska::excerpt(&source, &list, &out, required, false)).await?;
    match picked {
        Some(picked) => {
            // The excerpt keeps every stream index of the file, so the streams map as they are.
            let pairs: Vec<(u32, u32)> = picked.streams.iter().map(|&s| (s, s)).collect();
            extract(ffmpeg, &excerpt, muxer, format, &pairs, cache, key).await?;
            tracing::info!(
                tracks = ?picked.streams,
                way = "cues",
                count = if picked.by_writer { "writer" } else { "tag" },
                blocks = picked.blocks,
                ms = started.elapsed().as_millis() as u64,
                "subtitles: read from the index"
            );
        }
        None if whole_file_if_needed => {
            let pairs: Vec<(u32, u32)> = wanted.iter().map(|&t| (t, t)).collect();
            extract(ffmpeg, file, muxer, format, &pairs, cache, key).await?;
            tracing::info!(
                tracks = ?wanted,
                way = "full",
                ms = started.elapsed().as_millis() as u64,
                "subtitles: read in full"
            );
        }
        None => {
            tracing::info!(tracks = ?wanted, way = "skipped", "subtitles: no index for the other tracks, read on demand");
        }
    }
    Ok(())
}

/// One ffmpeg run writing each track to its own file in a temporary directory, then moved to the cache. Each track is a
/// stream of `file` with its cache key's track number; an excerpt keeps the file's stream indexes.
pub(crate) async fn extract(
    ffmpeg: &str,
    file: &Path,
    muxer: &str,
    format: &str,
    tracks: &[(u32, u32)],
    cache: &Disk,
    key: impl Fn(u32) -> String,
) -> laravel::Result<()> {
    let dir = std::env::temp_dir().join(format!("larafin-subtitles-{}", laravel::str::uuid().simple()));
    tokio::fs::create_dir_all(&dir).await?;
    let _gone = Gone(dir.clone());
    let outs: Vec<(String, String)> = tracks
        .iter()
        .map(|(stream, t)| {
            (
                format!("0:{stream}"),
                dir.join(format!("{t}.{format}")).display().to_string(),
            )
        })
        .collect();
    let mut args: Vec<&std::ffi::OsStr> = vec![
        ffmpeg.as_ref(),
        "-nostdin".as_ref(),
        "-v".as_ref(),
        "error".as_ref(),
    ];
    args.extend(larafin_disc::opening(file).iter().chain(&["-i"]).map(OsStr::new));
    args.push(file.as_os_str());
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
    for ((_, track), (_, out)) in tracks.iter().zip(&outs) {
        cache.put(&key(*track), tokio::fs::read(out).await?).await?;
    }
    Ok(())
}

/// Removes the temporary file or directory however the extraction ends, a request dropped mid-run included.
pub struct Gone(pub std::path::PathBuf);

impl Drop for Gone {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0).or_else(|_| std::fs::remove_file(&self.0));
    }
}

/// ffmpeg has no PGS encoder: a sup track is copied as it is, text tracks are converted.
pub(crate) fn copy_of(muxer: &str) -> &'static [&'static str] {
    if muxer == "sup" { &["-c", "copy"] } else { &[] }
}

pub(crate) fn subtitle_key(item: Uuid, stamp: &str, track: u32, format: &str) -> String {
    format!("hls-cache/{}/subtitles/{stamp}-{track}.{format}", item.simple())
}

#[cfg(test)]
mod tests {
    use super::muxer_of;

    #[test]
    fn ssa_and_pgs_urls_map_to_their_muxers() {
        assert_eq!((muxer_of("ssa"), muxer_of("sup"), muxer_of("xyz")), (Some("ass"), Some("sup"), None));
    }
}
