use std::ffi::OsString;
use std::path::Path;

use laravel::prelude::ToSpan;
use laravel::process::Process;
use laravel::{cache, storage};
use larafin_db::Item;

use crate::job::Jobs;

/// A cached segment is read back whole: 3 s of a copied 4K remux pass the 8 MiB of `Disk::get`.
pub(crate) const CACHED_SEGMENT_LIMIT: u64 = 512 * 1024 * 1024;

/// `cues::span` of `file`, kept in memory with the file's size and date.
pub(crate) async fn span(ffprobe: &str, file: &Path) -> laravel::Result<(f64, f64, f64)> {
    let key = format!("hls:span:{}:{}", file.display(), stamp(file).await);
    cache::store("memory")?.remember(&key, 1.days(), || crate::cues::span(ffprobe, file)).await
}

/// The key frames of `file`'s Matroska index, kept in memory with the file's size and date.
pub(crate) async fn index(file: &Path) -> laravel::Result<Option<Vec<f64>>> {
    let key = format!("hls:keys:{}:{}", file.display(), stamp(file).await);
    let file = file.to_owned();
    let read = || async move { Ok(laravel::task::spawn_blocking(move || larafin_matroska::keyframes(&file)).await?) };
    cache::store("memory")?.remember(&key, 1.days(), read).await
}

/// Whether `file`'s key frames come from its Matroska index: nothing to probe ahead.
pub async fn indexed(file: &Path) -> bool {
    index(file).await.is_ok_and(|keys| keys.is_some())
}

/// Reads the key frames of `item`'s file with ffprobe once per file size and date; returns their cache key.
pub async fn keyframes(ffprobe: &str, item: &Item) -> laravel::Result<String> {
    let making = laravel::resolve::<Jobs>().await?.making.clone();
    let file = item.local_path()?;
    let key = format!("hls-cache/{}/keyframes-{}.csv", item.id.simple(), stamp(&file).await);
    let mut args: Vec<OsString> = [
        ffprobe,
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-show_entries",
        "packet=pts_time,flags:format=start_time,duration",
        "-of",
        "csv",
    ]
    .map(OsString::from)
    .into();
    args.extend(larafin_disc::opening(&file).iter().map(OsString::from));
    args.push(file.into());
    // Reading every packet of a large file outlasts the request timeout: the probe runs on its own, once per file, so
    // the request the timeout dropped leaves it cached for the player's next try.
    let cached = key.clone();
    laravel::task::spawn(async move {
        let _probing = larafin_turns::turn(&making, cached.clone()).await;
        let cache = storage::disk("local")?;
        if !cache.exists(&cached).await? {
            let probe = Process::new(args).timeout(10.minutes()).run().await?;
            cache
                .put(&cached, probe.ensure_successful()?.output_bytes().to_vec())
                .await?;
        }
        Ok::<(), laravel::Error>(())
    })
    .await??;
    Ok(key)
}

pub(crate) async fn stamp(file: &Path) -> String {
    let meta = tokio::fs::metadata(file).await.ok();
    let modified = meta
        .as_ref()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    format!(
        "{}-{}",
        meta.map_or(0, |m| m.len()),
        modified.map_or(0, |d| d.as_secs())
    )
}
