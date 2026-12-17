//! YouTube videos for the extensions with the `youtube` permission: each is downloaded once, 720p H.264 at most with its
//! sound, and kept as one MP4 under the transcode dir; the oldest go past `MAX_BYTES`. YouTube's own API first (a second),
//! then the latest yt-dlp when it fails (a few seconds), then the client's embed when both do.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, SystemTime};

use crate::config::transcoding::Transcoding;

const FOLDER: &str = "youtube";
/// A video YouTube says is gone is tried again after a day: it may come back. Until then it is missing.
const RETRY: Duration = Duration::from_secs(86_400);
/// One yt-dlp could not fetch for another reason is left to the embed for an hour only: YouTube's refusals pass.
const FAILED_RETRY: Duration = Duration::from_secs(3_600);
/// A search yt-dlp could not run (rate limit, network) is tried again within the hour.
const SEARCH_ERROR_RETRY: Duration = Duration::from_secs(3_600);
const MAX_BYTES: u64 = 2 << 30;
const TIMEOUT: Duration = Duration::from_secs(120);
/// Merging the two streams copies them: no encoding, a fraction of a second of CPU.
const FORMAT: &str = "bv*[height<=720][vcodec^=avc1]+ba[ext=m4a]/b[ext=mp4][height<=720]";

/// One yt-dlp at a time for the whole server: cards passed over in a row would otherwise start a burst YouTube rate-limits.
static TURN: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
/// Two downloads through YouTube's API at once: each is a second or so.
static NATIVE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
/// The waits before each of the three new tries when YouTube rate-limits yt-dlp; the turn is kept meanwhile, so the others wait too.
const BACKOFF: [Duration; 3] = [Duration::from_secs(5), Duration::from_secs(15), Duration::from_secs(45)];

pub enum Video {
    Ready(PathBuf),
    Coming,
    /// yt-dlp could not fetch it within the day: the embed plays it.
    Failed,
    Missing,
}

/// YouTube's own word that the video is no more: removed, private, unavailable, not a network or bot check failure.
fn gone(error: &str) -> bool {
    ["video is unavailable", "Private video", "has been removed", "account associated with this video has been terminated"].iter().any(|s| error.contains(s))
}

/// YouTube refusing for the number of requests. Not its passing 403 on a video's data: waiting for it held the turn a minute
/// while every other card queued; the native download already asked twice.
fn limited(error: &str) -> bool {
    ["HTTP Error 429", "Too Many Requests", "rate-limit", "rate limit"].iter().any(|s| error.contains(s))
}

/// yt-dlp's output for the arguments `args` sets, run in its turn and tried again three times when rate-limited; else its error.
async fn yt_dlp(args: impl Fn(&mut tokio::process::Command)) -> Result<String, String> {
    let config = laravel::config().section::<Transcoding>().clone();
    let _turn = TURN.acquire().await.map_err(|e| e.to_string())?;
    let binary = super::ytdlp::binary(&config.yt_dlp, &dir().join("yt-dlp")).await;
    let mut error = String::new();
    for wait in std::iter::once(Duration::ZERO).chain(BACKOFF) {
        tokio::time::sleep(wait).await;
        let mut command = tokio::process::Command::new(&binary);
        args(&mut command);
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        let done = tokio::time::timeout(TIMEOUT, command.output()).await.map_err(|_| "yt-dlp ran for two minutes".to_owned())?.map_err(|e| e.to_string())?;
        if done.status.success() {
            return Ok(String::from_utf8_lossy(&done.stdout).into_owned());
        }
        error = String::from_utf8_lossy(&done.stderr).trim().chars().take(500).collect();
        if !limited(&error) {
            break;
        }
        tracing::info!(%error, "YouTube refused yt-dlp, tried again");
    }
    Err(error)
}

/// Whether YouTube still serves `key` to embed: its oEmbed answers 401, 403 or 404 for a video not embeddable, private or
/// removed, and the key is then marked gone for a day. Unknown (network) counts as served.
pub async fn alive(key: &str) -> bool {
    let mark = dir().join(format!("{key}.gone"));
    if tokio::fs::metadata(&mark).await.and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age < RETRY)) {
        return false;
    }
    let url = format!("https://www.youtube.com/oembed?format=json&url=https://www.youtube.com/watch?v={key}");
    let Ok(answer) = laravel::http::client::get(&url).await else { return true };
    if ![401, 403, 404].contains(&answer.status().as_u16()) {
        return true;
    }
    drop(tokio::fs::create_dir_all(dir()).await);
    drop(tokio::fs::write(mark, b"").await);
    false
}

/// Whether the video of `key` is already kept here: it plays without asking YouTube anything.
pub async fn kept(key: &str) -> bool {
    tokio::fs::metadata(dir().join(format!("{key}.mp4"))).await.is_ok()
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
    for (mark, answer, retry) in [("gone", Video::Missing, RETRY), ("failed", Video::Failed, FAILED_RETRY)] {
        if let Ok(at) = tokio::fs::metadata(dir.join(format!("{key}.{mark}"))).await.and_then(|m| m.modified())
            && at.elapsed().is_ok_and(|age| age < retry)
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

/// What YouTube's search gave for an item: a trailer's key, nothing yet, or nothing that fits.
pub enum Found {
    Key(String),
    Coming,
    Missing,
}

/// A trailer YouTube's search finds for an item TMDB has none for: searched once in the background, kept, and tried again
/// after a day when nothing fitted. `titles` are the item's names, `query` what follows the first in the search.
pub async fn search(item: &str, titles: Vec<String>, query: String) -> Found {
    let dir = dir().join("search");
    let file = dir.join(item);
    if let Ok(meta) = tokio::fs::metadata(&file).await {
        let key = tokio::fs::read_to_string(&file).await.unwrap_or_default();
        if valid(key.trim()) {
            return Found::Key(key.trim().to_owned());
        }
        if meta.modified().ok().and_then(|at| at.elapsed().ok()).is_some_and(|age| age < RETRY) {
            return Found::Missing;
        }
    }
    let failed = dir.join(format!("{item}.error"));
    if tokio::fs::metadata(&failed).await.and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age < SEARCH_ERROR_RETRY)) {
        return Found::Missing;
    }
    let running = format!("youtube-search:{item}");
    if super::RUNNING.lock().unwrap().insert(running.clone()) {
        laravel::task::spawn(async move {
            let _running = super::Running(running);
            let found = find(&titles, &query).await;
            drop(tokio::fs::create_dir_all(&dir).await);
            match found {
                Ok(key) => drop(tokio::fs::write(&file, key.unwrap_or_default()).await),
                Err(error) => {
                    tracing::warn!(%error, "YouTube search failed");
                    drop(tokio::fs::write(&failed, b"").await);
                }
            }
        });
    }
    Found::Coming
}

async fn find(titles: &[String], query: &str) -> Result<Option<String>, String> {
    // Plain words: a leading `-` would exclude the word from the search.
    let search = format!("{} {query}", plain(titles.first().map_or("", String::as_str)));
    match super::innertube::search(&search).await {
        Ok(results) => return Ok(pick(&results, titles)),
        Err(error) => tracing::info!(%error, "YouTube's search API failed, yt-dlp"),
    }
    let search = format!("ytsearch5:{search}");
    let results = yt_dlp(|command| {
        command.args(["--no-config", "--no-warnings", "--flat-playlist", "--print", "%(id)s\t%(duration)s\t%(title)s"]).arg(&search);
    })
    .await?;
    Ok(pick(&results, titles))
}

/// The first result as short as a trailer whose title names the item: an episode, an interview or another title is left.
fn pick(results: &str, titles: &[String]) -> Option<String> {
    let names: Vec<String> = titles.iter().map(|t| format!(" {} ", plain(t))).filter(|t| t.trim() != "").collect();
    let short: Vec<(&str, String)> = results
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(3, '\t');
            let (key, duration, title) = (parts.next()?, parts.next()?, parts.next()?);
            let seconds: f64 = duration.parse().ok()?;
            (valid(key) && (15.0..=300.0).contains(&seconds)).then(|| (key, format!(" {} ", plain(title))))
        })
        .collect();
    // A title in another language than the item's ("Reincarnated as a Sword") still says what it is.
    let trailer = |title: &str| [" trailer ", " bande annonce ", " teaser ", " pv ", "予告"].iter().any(|w| title.contains(w));
    let named = short.iter().find(|(_, title)| names.iter().any(|n| title.contains(n.as_str())));
    named.or_else(|| short.iter().find(|(_, title)| trailer(title))).map(|(key, _)| (*key).to_owned())
}

/// Lowercase words, punctuation dropped: "TSUKIMICHI -Moonlit Fantasy-" is "tsukimichi moonlit fantasy".
fn plain(text: &str) -> String {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect::<Vec<_>>().join(" ")
}

async fn download(dir: &Path, key: &str) -> Result<(), String> {
    tokio::fs::create_dir_all(dir).await.map_err(|e| e.to_string())?;
    let config = laravel::config().section::<Transcoding>().clone();
    let native = {
        let queued = std::time::Instant::now();
        let _turn = NATIVE.acquire().await.map_err(|e| e.to_string())?;
        if queued.elapsed() > Duration::from_millis(200) {
            tracing::info!(key, waited = queued.elapsed().as_millis(), "YouTube's API download waited its turn");
        }
        super::innertube::download(dir, key, &config.ffmpeg).await
    };
    match native {
        Ok(()) => return Ok(()),
        Err(error) => tracing::info!(%error, key, "YouTube's API download failed, yt-dlp"),
    }
    let part = dir.join(format!("{key}.part.mp4"));
    yt_dlp(|command| {
        command.args(["--no-config", "--no-playlist", "--quiet", "--no-warnings", "--no-progress", "-f", FORMAT, "--merge-output-format", "mp4", "-o"]).arg(&part);
        if config.ffmpeg.contains('/') {
            command.arg("--ffmpeg-location").arg(&config.ffmpeg);
        }
        command.arg(format!("https://www.youtube.com/watch?v={key}"));
    })
    .await?;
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
    fn every_fallback_of_the_format_stays_within_720p() {
        assert!(super::FORMAT.split('/').all(|alternative| alternative.contains("[height<=720]")));
    }

    #[test]
    fn only_youtube_s_word_makes_a_video_gone() {
        assert!(super::gone("ERROR: [youtube] CycCFqSRSiI: This video is unavailable"));
        assert!(!super::gone("ERROR: unable to download video data: HTTP Error 403: Forbidden"));
        assert!(!super::limited("ERROR: unable to download video data: HTTP Error 403: Forbidden"));
    }

    #[test]
    fn a_search_keeps_the_first_short_video_naming_the_item() {
        let results = "aaaaaaaaaaa\t2117\tHot Ones : an interview\nbbbbbbbbbbb\t74\tBande-annonce de Sacred Lies\nccccccccccc\t96\tÀ FEU DOUX - BANDE-ANNONCE\n";
        assert_eq!(super::pick(results, &["À feu doux".into()]).as_deref(), Some("ccccccccccc"));
        assert_eq!(super::pick(results, &["Sacrée galère".into()]).as_deref(), Some("bbbbbbbbbbb"));
        assert_eq!(super::pick("aaaaaaaaaaa\t2117\tHot Ones trailer\n", &["Hot Ones".into()]), None);
        assert_eq!(super::plain("TSUKIMICHI -Moonlit Fantasy-"), "tsukimichi moonlit fantasy");
    }
}
