//! Live channels as HLS: one ffmpeg per channel writes a sliding playlist that its viewers share; it stops once nobody asks for it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use laravel::OrAbort;
use laravel::process::{Process, RunningProcess};
use laravel::str::Uuid;

use crate::config::transcoding::Transcoding;
use crate::jellyfin::live_tv::{input, recorder};
use crate::models::{Channel, TunerHost, disk_file};

/// A live encode is stopped after this long without a playlist or segment request.
const IDLE: Duration = Duration::from_secs(30);
const SEGMENT_SECONDS: &str = "3";

struct Session {
    process: RunningProcess,
    seen: Instant,
}

static SESSIONS: LazyLock<Mutex<HashMap<Uuid, Session>>> = LazyLock::new(Default::default);

fn dir(channel: Uuid) -> laravel::Result<PathBuf> {
    disk_file("local", &format!("live-hls/{}", channel.simple()))
}

static STARTING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The channels whose live encode runs, each holding a tuner.
pub fn running() -> Vec<Uuid> {
    SESSIONS.lock().unwrap_or_else(PoisonError::into_inner).iter().filter(|(_, s)| s.process.running()).map(|(id, _)| *id).collect()
}

/// The variant playlist of a channel, starting its encode if needed; segments are named `hls/live/{n}.ts?{query}`.
/// A new encode on a tuner whose streams are all taken is a 500, as Jellyfin's unmapped `LiveTvConflictException`.
pub async fn playlist(channel: &Channel, query: &str) -> laravel::Result<String> {
    let index = dir(channel.id)?.join("index.m3u8");
    {
        // Two viewers at once would both see a free tuner, then both start an encode on it.
        let _turn = STARTING.lock().await;
        if !alive(channel.id) && recorder::tuner_full(channel).await? {
            return Err(laravel::abort(500));
        }
        let host = TunerHost::find(channel.tuner_host_id).await?.or_abort(404)?;
        start(channel, &host).await?;
    }
    // The first segment takes a few seconds: the tuner has to send a key frame and ffmpeg a whole segment.
    for _ in 0..100 {
        if let Ok(text) = tokio::fs::read_to_string(&index).await
            && text.contains(".ts") {
                return Ok(rewrite(&text, query));
            }
        if !alive(channel.id) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    Err(laravel::abort(500))
}

/// Segment `n` of the channel's encode, while it is still in the playlist.
pub async fn segment(channel: Uuid, n: u32) -> laravel::Result<Vec<u8>> {
    if let Some(session) = SESSIONS.lock().unwrap_or_else(PoisonError::into_inner).get_mut(&channel) {
        session.seen = Instant::now();
    }
    tokio::fs::read(dir(channel)?.join(format!("{n}.ts"))).await.map_err(|_| laravel::abort(404))
}

/// Stops the channel's encode and drops its segments.
pub async fn stop(channel: Uuid) {
    SESSIONS.lock().unwrap_or_else(PoisonError::into_inner).remove(&channel);
    if let Ok(dir) = dir(channel) {
        let _ = tokio::fs::remove_dir_all(dir).await;
    }
}

/// Stops the encodes nobody asked for lately, and those whose ffmpeg exited; run every 10 seconds.
pub async fn reap() -> laravel::Result<()> {
    let stale: Vec<Uuid> = SESSIONS.lock().unwrap_or_else(PoisonError::into_inner).iter().filter(|(_, s)| s.seen.elapsed() > IDLE || !s.process.running()).map(|(id, _)| *id).collect();
    for channel in stale {
        stop(channel).await;
    }
    Ok(())
}

fn alive(channel: Uuid) -> bool {
    SESSIONS.lock().unwrap_or_else(PoisonError::into_inner).get(&channel).is_some_and(|s| s.process.running())
}

/// Starts ffmpeg on the tuner stream unless it already runs; H.264 and stereo AAC, as Jellyfin's live transcode. One at a time
/// (`STARTING`): the folder is made between the look at the sessions and the new one.
async fn start(channel: &Channel, host: &TunerHost) -> laravel::Result<()> {
    if let Some(session) = SESSIONS.lock().unwrap_or_else(PoisonError::into_inner).get_mut(&channel.id).filter(|s| s.process.running()) {
        session.seen = Instant::now();
        return Ok(());
    }
    let dir = dir(channel.id)?;
    let _ = tokio::fs::remove_dir_all(&dir).await;
    tokio::fs::create_dir_all(&dir).await?;
    let ffmpeg = laravel::config().section::<Transcoding>().ffmpeg.clone();
    let (segments, index) = (dir.join("%d.ts").display().to_string(), dir.join("index.m3u8").display().to_string());
    let keys = format!("expr:gte(t,n_forced*{SEGMENT_SECONDS})");
    let mut args: Vec<&str> = vec![ffmpeg.as_str(), "-nostdin", "-v", "error"];
    let (input, cap) = (input::args(host, &channel.stream_url), input::bitrate_cap(host));
    args.extend(input.iter().map(String::as_str));
    args.extend(["-i", channel.stream_url.as_str(), "-map", "0:v:0?", "-map", "0:a:0?", "-c:v", "libx264", "-preset", "veryfast", "-bf", "0"]);
    args.extend(cap.iter().map(String::as_str));
    args.extend([
        "-vf", "scale=-2:'min(1080,ih)',format=yuv420p", "-force_key_frames", keys.as_str(),
        "-c:a", "aac", "-ac", "2", "-b:a", "160k", "-f", "hls", "-hls_time", SEGMENT_SECONDS, "-hls_list_size", "6",
        "-hls_flags", "delete_segments", "-hls_segment_filename", segments.as_str(), index.as_str(),
    ]);
    let process = Process::new(args).forever().start().map_err(|_| laravel::abort(500))?;
    SESSIONS.lock().unwrap_or_else(PoisonError::into_inner).insert(channel.id, Session { process, seen: Instant::now() });
    Ok(())
}

/// ffmpeg's playlist with its segment file names turned into this server's segment URLs.
fn rewrite(text: &str, query: &str) -> String {
    text.lines().map(|line| if line.starts_with('#') || line.is_empty() { line.to_owned() } else { format!("hls/live/{line}?{query}") }).collect::<Vec<_>>().join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    #[test]
    fn segments_point_at_the_server() {
        let text = "#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:4\n#EXTINF:3.000000,\n4.ts\n";
        assert_eq!(super::rewrite(text, "a=1"), "#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:4\n#EXTINF:3.000000,\nhls/live/4.ts?a=1\n");
    }
}
