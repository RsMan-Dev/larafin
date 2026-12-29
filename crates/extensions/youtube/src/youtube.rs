//! YouTube videos for the extensions with the `youtube` permission, streamed and never kept: their two tracks (720p H.264
//! at most, and its sound) are relayed range by range as the client's MediaSource asks, googlevideo's addresses holding
//! for this server only. YouTube's own API gives the tracks (a fraction of a second), the latest yt-dlp when it fails, the
//! client's embed when both do.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::innertube::{self, Track};

const FOLDER: &str = "youtube";
/// A video YouTube says is gone is tried again after a day: it may come back. Until then it is missing.
const RETRY: Duration = Duration::from_secs(86_400);
/// A search yt-dlp could not run (rate limit, network) is tried again within the hour.
const SEARCH_ERROR_RETRY: Duration = Duration::from_secs(3_600);
/// googlevideo's addresses last hours: the tracks found are kept in memory well within that.
const TRACKS_AGE: Duration = Duration::from_secs(3_600);
const TIMEOUT: Duration = Duration::from_secs(120);
/// Two tracks MediaSource takes: fragmented MP4, H.264 and AAC.
const FORMAT: &str = "bv*[height<=720][vcodec^=avc1][ext=mp4]+ba[ext=m4a]";

/// One yt-dlp at a time for the whole server: cards passed over in a row would otherwise start a burst YouTube rate-limits.
static TURN: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
/// The waits before each of the three new tries when YouTube rate-limits yt-dlp; the turn is kept meanwhile, so the others wait too.
const BACKOFF: [Duration; 3] = [Duration::from_secs(5), Duration::from_secs(15), Duration::from_secs(45)];

/// A trailer's video and audio tracks.
#[derive(Clone)]
pub struct Tracks {
    pub video: Track,
    pub audio: Track,
}

static TRACKS: Mutex<Option<HashMap<String, (Instant, Tracks)>>> = Mutex::new(None);

/// The searches under way: a card asked for twice starts one search.
static RUNNING: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(Default::default);

/// Frees its search's place when the search ends, even by a panic.
struct Running(String);

impl Drop for Running {
    fn drop(&mut self) {
        RUNNING.lock().unwrap().remove(&self.0);
    }
}

/// Where the program and the files of the trailers go: the transcode directory's `youtube` folder, and the yt-dlp the
/// admin configured, `yt-dlp` for the release kept there.
#[derive(Clone)]
pub struct Tools {
    yt_dlp: String,
    transcode_dir: PathBuf,
}

impl Tools {
    pub fn new(yt_dlp: &str, transcode_dir: &str) -> Self {
        Self { yt_dlp: yt_dlp.to_owned(), transcode_dir: PathBuf::from(transcode_dir) }
    }

    fn dir(&self) -> PathBuf {
        self.transcode_dir.join(FOLDER)
    }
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
async fn yt_dlp(tools: &Tools, args: impl Fn(&mut tokio::process::Command)) -> Result<String, String> {
    let _turn = TURN.acquire().await.map_err(|e| e.to_string())?;
    let binary = super::ytdlp::binary(&tools.yt_dlp, &tools.dir().join("yt-dlp")).await;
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
pub async fn alive(key: &str, tools: &Tools) -> bool {
    let mark = gone_mark(tools, key);
    if tokio::fs::metadata(&mark).await.and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age < RETRY)) {
        return false;
    }
    let url = format!("https://www.youtube.com/oembed?format=json&url=https://www.youtube.com/watch?v={key}");
    let Ok(answer) = laravel::http::client::get(&url).await else { return true };
    if ![401, 403, 404].contains(&answer.status().as_u16()) {
        return true;
    }
    drop(tokio::fs::create_dir_all(tools.dir()).await);
    drop(tokio::fs::write(mark, b"").await);
    false
}

/// A YouTube id: eleven letters, digits, `-` or `_`.
pub fn valid(key: &str) -> bool {
    key.len() == 11 && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn gone_mark(tools: &Tools, key: &str) -> PathBuf {
    tools.dir().join(format!("{key}.gone"))
}

/// The tracks of `key`: those found within the hour, else YouTube's API's, else yt-dlp's. `Err(true)` when YouTube says
/// the video is gone (marked for a day), `Err(false)` when neither could get them.
pub async fn tracks(key: &str, tools: &Tools) -> Result<Tracks, bool> {
    if let Some(found) = kept(key) {
        return Ok(found);
    }
    if tokio::fs::metadata(gone_mark(tools, key)).await.and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age < RETRY)) {
        return Err(true);
    }
    let found = match innertube::tracks(key, false).await {
        Ok((video, audio)) => Ok(Tracks { video, audio }),
        Err(error) => {
            tracing::info!(%error, key, "YouTube's API gave no tracks, yt-dlp");
            yt_dlp_tracks(tools, key).await
        }
    };
    match found {
        Ok(tracks) => Ok(keep(key, tracks)),
        Err(error) => {
            tracing::warn!(%error, key, "no YouTube video");
            if !gone(&error) {
                return Err(false);
            }
            drop(tokio::fs::create_dir_all(tools.dir()).await);
            drop(tokio::fs::write(gone_mark(tools, key), b"").await);
            Err(true)
        }
    }
}

fn kept(key: &str) -> Option<Tracks> {
    let kept = TRACKS.lock().unwrap();
    kept.as_ref()?.get(key).filter(|(at, _)| at.elapsed() < TRACKS_AGE).map(|(_, tracks)| tracks.clone())
}

fn keep(key: &str, tracks: Tracks) -> Tracks {
    let mut kept = TRACKS.lock().unwrap();
    let kept = kept.get_or_insert_with(HashMap::new);
    kept.retain(|_, (at, _)| at.elapsed() < TRACKS_AGE);
    kept.insert(key.to_owned(), (Instant::now(), tracks.clone()));
    tracks
}

/// Bytes `start..=end` of a track of `key`, its audio or its video. googlevideo's passing 403 gets a new visitor's tracks once.
pub async fn relay(key: &str, audio: bool, start: u64, end: u64, tools: &Tools) -> Result<laravel::axum::body::Bytes, String> {
    let pick = |tracks: &Tracks| if audio { tracks.audio.clone() } else { tracks.video.clone() };
    let tracks = tracks(key, tools).await.map_err(|_| format!("no tracks for {key}"))?;
    match innertube::range(&pick(&tracks), start, end).await {
        Err(error) if error.contains("403 Forbidden") => {
            tracing::info!(%error, key, "googlevideo refused a range, new tracks");
            let (video, audio) = innertube::tracks(key, true).await?;
            innertube::range(&pick(&keep(key, Tracks { video, audio })), start, end).await
        }
        done => done,
    }
}

/// The tracks yt-dlp picks with `FORMAT`, with the addresses and user agent it would download them with.
async fn yt_dlp_tracks(tools: &Tools, key: &str) -> Result<Tracks, String> {
    let out = yt_dlp(tools, |command| {
        command.args(["--no-config", "--no-playlist", "--no-warnings", "-J", "-f", FORMAT]).arg(format!("https://www.youtube.com/watch?v={key}"));
    })
    .await?;
    let info: Value = serde_json::from_str(&out).map_err(|e| e.to_string())?;
    let track = |format: &Value, kind: &str, codec: &str| -> Option<Track> {
        let size = format["filesize"].as_u64().filter(|size| *size > 0)?;
        let ua = format["http_headers"]["User-Agent"].as_str().unwrap_or("Mozilla/5.0");
        Some(Track::new(format["url"].as_str()?.to_owned(), size, format!("{kind}/mp4; codecs=\"{}\"", format[codec].as_str()?), ua.to_owned()))
    };
    let formats = info["requested_formats"].as_array().ok_or("yt-dlp gave no requested_formats")?;
    let find = |kind: &str, codec: &str| formats.iter().filter(|f| f[codec].as_str().is_some_and(|c| c != "none")).find_map(|f| track(f, kind, codec));
    Ok(Tracks { video: find("video", "vcodec").ok_or("yt-dlp gave no video track")?, audio: find("audio", "acodec").ok_or("yt-dlp gave no audio track")? })
}

/// What YouTube's search gave for an item: a trailer's key, nothing yet, or nothing that fits.
pub enum Found {
    Key(String),
    Coming,
    Missing,
}

/// A trailer YouTube's search finds for an item TMDB has none for: searched once in the background, kept, and tried again
/// after a day when nothing fitted. `titles` are the item's names, `query` what follows the first in the search.
pub async fn search(item: &str, titles: Vec<String>, query: String, tools: &Tools) -> Found {
    let dir = tools.dir().join("search");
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
    if RUNNING.lock().unwrap().insert(running.clone()) {
        let tools = tools.clone();
        laravel::task::spawn(async move {
            let _running = Running(running);
            let found = find(&tools, &titles, &query).await;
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

async fn find(tools: &Tools, titles: &[String], query: &str) -> Result<Option<String>, String> {
    // Plain words: a leading `-` would exclude the word from the search.
    let search = format!("{} {query}", plain(titles.first().map_or("", String::as_str)));
    match super::innertube::search(&search).await {
        Ok(results) => return Ok(pick(&results, titles)),
        Err(error) => tracing::info!(%error, "YouTube's search API failed, yt-dlp"),
    }
    let search = format!("ytsearch5:{search}");
    let results = yt_dlp(tools, |command| {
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

#[cfg(test)]
mod tests {
    #[test]
    fn only_youtube_ids_are_valid() {
        assert!(super::valid("nt072CQk-FU"));
        assert!(!super::valid("../etc/pass"));
        assert!(!super::valid("short"));
    }

    #[test]
    fn the_format_is_two_mp4_tracks_within_720p() {
        assert!(!super::FORMAT.contains('/') && super::FORMAT.contains("[height<=720]") && super::FORMAT.contains('+'));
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

    #[test]
    fn a_key_of_eleven_dashes_and_underscores_is_valid() {
        assert!(super::valid("-_-_-_-_-_-"));
    }

    #[test]
    fn an_empty_key_is_not_a_video() {
        assert!(!super::valid(""));
    }

    #[test]
    fn a_key_of_twelve_characters_is_not_a_video() {
        assert!(!super::valid("nt072CQk-FUx"));
    }

    #[test]
    fn a_key_with_a_space_is_not_a_video() {
        assert!(!super::valid("nt072CQk FU"));
    }

    #[test]
    fn a_removed_video_message_makes_the_video_gone() {
        assert!(super::gone("ERROR: This video has been removed by the uploader"));
    }

    #[test]
    fn a_rate_limit_is_limited() {
        assert!(super::limited("ERROR: [youtube] abc: HTTP Error 429: Too Many Requests"));
    }

    #[test]
    fn a_rate_limit_is_not_taken_for_a_removed_video() {
        assert!(!super::gone("ERROR: [youtube] abc: HTTP Error 429: Too Many Requests"));
    }

    #[test]
    fn an_empty_title_has_no_words() {
        assert_eq!(super::plain(""), "");
    }

    #[test]
    fn no_search_result_picks_no_key() {
        assert_eq!(super::pick("", &["Any".into()]), None);
    }

    #[test]
    fn a_result_shorter_than_fifteen_seconds_is_left() {
        assert_eq!(super::pick("aaaaaaaaaaa\t14.9\tTrailer of Any\n", &["Any".into()]), None);
    }

    #[test]
    fn a_result_longer_than_five_minutes_is_left() {
        assert_eq!(super::pick("aaaaaaaaaaa\t300.5\tTrailer of Any\n", &["Any".into()]), None);
    }

    #[test]
    fn a_result_with_an_invalid_key_is_left() {
        assert_eq!(super::pick("short\t60\tTrailer of Any\n", &["Any".into()]), None);
    }
}
