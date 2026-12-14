//! YouTube videos for the extensions with the `youtube` permission: each is downloaded once with yt-dlp, 720p H.264 at
//! most with its sound, and kept as one MP4 under the transcode dir; the oldest go past `MAX_BYTES`.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, SystemTime};

use crate::config::transcoding::Transcoding;

const FOLDER: &str = "youtube";
/// A failed video is tried again after a day: it may come back, yt-dlp may be updated. Until then a video YouTube says is
/// gone is missing, and one yt-dlp could not fetch for another reason is left to the embed.
const RETRY: Duration = Duration::from_secs(86_400);
const MAX_BYTES: u64 = 2 << 30;
const TIMEOUT: Duration = Duration::from_secs(120);
/// Merging the two streams copies them: no encoding, a fraction of a second of CPU.
const FORMAT: &str = "bv*[height<=720][vcodec^=avc1]+ba[ext=m4a]/b[ext=mp4][height<=720]/b[ext=mp4]";

pub enum Video {
    Ready(PathBuf),
    Coming,
    Missing,
}

/// YouTube's own word that the video is no more: removed, private, unavailable, not a network or bot check failure.
fn gone(error: &str) -> bool {
    ["video is unavailable", "Private video", "has been removed", "account associated with this video has been terminated"].iter().any(|s| error.contains(s))
}

/// A YouTube id: eleven letters, digits, `-` or `_`.
pub fn valid(key: &str) -> bool {
    key.len() == 11 && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn dir() -> PathBuf {
    Path::new(&laravel::config().section::<Transcoding>().transcode_dir).join(FOLDER)
}

/// The video of `key` when it is there; otherwise its download starts, unless one runs or it failed within a day.
pub async fn video(key: &str) -> Video {
    let dir = dir();
    let file = dir.join(format!("{key}.mp4"));
    if tokio::fs::metadata(&file).await.is_ok() {
        return Video::Ready(file);
    }
    for (mark, answer) in [("gone", Video::Missing), ("failed", Video::Coming)] {
        if let Ok(at) = tokio::fs::metadata(dir.join(format!("{key}.{mark}"))).await.and_then(|m| m.modified())
            && at.elapsed().is_ok_and(|age| age < RETRY)
        {
            return answer;
        }
    }
    let running = format!("youtube:{key}");
    if super::RUNNING.lock().unwrap().insert(running.clone()) {
        let key = key.to_owned();
        laravel::task::spawn(async move {
            let _running = super::Running(running);
            if let Err(error) = download(&dir, &key).await {
                tracing::warn!(%error, key, "no YouTube video");
                let mark = if gone(&error) { "gone" } else { "failed" };
                drop(tokio::fs::write(dir.join(format!("{key}.{mark}")), b"").await);
            }
            drop(trim(&dir).await);
        });
    }
    Video::Coming
}

async fn download(dir: &Path, key: &str) -> Result<(), String> {
    tokio::fs::create_dir_all(dir).await.map_err(|e| e.to_string())?;
    let config = laravel::config().section::<Transcoding>().clone();
    let part = dir.join(format!("{key}.part.mp4"));
    let mut command = tokio::process::Command::new(&config.yt_dlp);
    command.args(["--no-config", "--no-playlist", "--quiet", "--no-warnings", "--no-progress", "-f", FORMAT, "--merge-output-format", "mp4", "-o"]).arg(&part);
    if config.ffmpeg.contains('/') {
        command.arg("--ffmpeg-location").arg(&config.ffmpeg);
    }
    command.arg(format!("https://www.youtube.com/watch?v={key}")).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).kill_on_drop(true);
    let done = tokio::time::timeout(TIMEOUT, command.output()).await.map_err(|_| "yt-dlp ran for two minutes".to_owned())?.map_err(|e| e.to_string())?;
    if !done.status.success() {
        return Err(String::from_utf8_lossy(&done.stderr).trim().chars().take(500).collect());
    }
    tokio::fs::rename(&part, dir.join(format!("{key}.mp4"))).await.map_err(|e| e.to_string())
}

/// Deletes the least recently made videos while the folder is over `MAX_BYTES`.
async fn trim(dir: &Path) -> std::io::Result<()> {
    let mut files = Vec::new();
    let mut entries = tokio::fs::read_dir(dir).await?;
    while let Some(entry) = entries.next_entry().await? {
        let meta = entry.metadata().await?;
        if entry.path().extension().is_some_and(|e| e == "mp4") {
            files.push((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), meta.len(), entry.path()));
        }
    }
    files.sort();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    for (_, size, path) in files {
        if total <= MAX_BYTES {
            break;
        }
        tokio::fs::remove_file(path).await?;
        total -= size;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_youtube_ids_are_valid() {
        assert!(super::valid("nt072CQk-FU"));
        assert!(!super::valid("../etc/pass"));
        assert!(!super::valid("short"));
    }

    #[test]
    fn only_youtube_s_word_makes_a_video_gone() {
        assert!(super::gone("ERROR: [youtube] CycCFqSRSiI: This video is unavailable"));
        assert!(!super::gone("ERROR: unable to download video data: HTTP Error 403: Forbidden"));
    }
}
