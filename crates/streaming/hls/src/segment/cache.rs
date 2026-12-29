use std::path::Path;

use laravel::cache;
use laravel::prelude::*;
use laravel::storage::{self, Disk};
use laravel::stream::TryStreamExt;
use larafin_db::Item;
use larafin_settings::Transcoding;
use larafin_turns::Turn;
use sha2::{Digest, Sha256};

use crate::hls::{Plan, stamp};

/// Writes `files` to the cache and purges it, behind the answer: a background task in the request's application context
/// keeps the segment's `making` turn until the write is done, so a second request for it waits, then finds the cache.
pub(crate) fn store_behind(files: Vec<(String, Vec<u8>)>, making: Turn, n: i64) {
    let task = laravel::task::background(async move {
        let _making = making;
        let stored: laravel::Result<()> = async {
            let cache = storage::disk("local")?;
            for (path, bytes) in files {
                cache.put(&path, bytes).await?;
            }
            purge(&cache).await
        }
        .await;
        if let Err(error) = stored {
            tracing::warn!(%error, segment = n, "segment not cached");
        }
        Ok(())
    });
    if let Err(error) = task {
        tracing::warn!(%error, segment = n, "segment cache write not started");
    }
}

/// What ffmpeg writes for a plan: bumped when its arguments change the segments, so that a cache made before is not served.
/// 2: no chapter track. 3: picture subtitles stretched to the video. 4: a copied video cut by one run. 5: copy cuts and fMP4 headers fixed. 6: copy cuts counted from the first packet's real pts.  7: fMP4 copy runs one second later, no negative tfdt. 8: keyed transcodes. 9: a segment's audio starts at the key frame's dts, encoded audio on its frame grid. 10: a run from 0:00 is not shifted. 11: the cuts of a film whose picture starts late. 12: a copy run's sound starts where an encoded one's ends, and keyed frames keep their own times. 13: the index behind a second seek head is read, and so are its key frames. 14: frames keep their own times. 15: copies made by the encoder; every fMP4 one second later.
const SEGMENT_FORMAT: u32 = 15;

/// The cache directory of the segments of `item` made with `plan`: hashed from the plan, the segment format and the file's size and date.
pub(crate) async fn shape(item: &Item, plan: &Plan, file: &Path) -> String {
    let digest = Sha256::digest(format!("{SEGMENT_FORMAT}{plan:?}{}", stamp(file).await));
    format!("hls-cache/{}/{}", item.id.simple(), hex::encode(&digest[..8]))
}

/// Drops the oldest cached files while `hls-cache/` is over `hls_cache_max_bytes`; runs at most once a minute.
pub(crate) async fn purge(cache: &Disk) -> laravel::Result<()> {
    if !cache::add("hls:purge", true, 1.minutes()).await? {
        return Ok(());
    }
    let started = std::time::Instant::now();
    let max = laravel::config().section::<Transcoding>().hls_cache_max_bytes;
    let paths: Vec<String> = cache.all_files("hls-cache").try_collect().await?;
    let listed = paths.len();
    let mut entries = Vec::new();
    let mut total = 0;
    for path in paths {
        let size = cache.size(&path).await?;
        total += size;
        entries.push((cache.last_modified(&path).await?, size, path));
    }
    entries.sort();
    let mut deleted = 0;
    for (_, size, path) in entries {
        if total <= max {
            break;
        }
        cache.delete(&path).await?;
        total -= size;
        deleted += 1;
    }
    let elapsed = started.elapsed().as_millis();
    if elapsed > 200 {
        tracing::warn!(listed, deleted, elapsed_ms = elapsed as u64, "hls cache purge slow");
    }
    Ok(())
}

/// Deletes the segments of `dir` the player will not seek back to (EnableSegmentDeletion).
pub(crate) async fn prune(
    cache: &Disk,
    dir: &str,
    requested: i64,
    segment_seconds: f64,
    keep_seconds: i64,
) -> laravel::Result<()> {
    let paths: Vec<String> = cache.all_files(dir).try_collect().await?;
    let index = |path: &String| Path::new(path).file_stem()?.to_str()?.parse::<i64>().ok();
    let existing: Vec<i64> = paths.iter().filter_map(index).collect();
    for n in stale_segments(requested, segment_seconds, keep_seconds, &existing) {
        for path in paths.iter().filter(|path| index(path) == Some(n)) {
            drop(cache.delete(path).await);
        }
    }
    Ok(())
}

/// The indexes of `existing` more than `keep_seconds` before segment `requested`; the fMP4 header (-1) is never one.
fn stale_segments(requested: i64, segment_seconds: f64, keep_seconds: i64, existing: &[i64]) -> Vec<i64> {
    let keep = if keep_seconds <= 0 { 720 } else { keep_seconds };
    let floor = requested as f64 - keep as f64 / segment_seconds;
    existing
        .iter()
        .copied()
        .filter(|&n| n >= 0 && (n as f64) < floor)
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn stale_segments_keep_720_seconds_behind_the_asked_one() {
        let existing: Vec<i64> = (-1..200).collect();
        let stale = super::stale_segments(200, 6.0, 720, &existing);
        assert_eq!(stale, (0..80).collect::<Vec<i64>>());
        assert_eq!(super::stale_segments(200, 6.0, 0, &existing), stale);
        assert!(super::stale_segments(10, 6.0, 720, &existing).is_empty());
    }
}
