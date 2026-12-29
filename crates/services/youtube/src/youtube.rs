//! YouTube videos for the extensions with the `youtube` permission, streamed and never kept: their two tracks (720p H.264
//! at most, and its sound) are relayed range by range as the client's MediaSource asks, googlevideo's addresses holding
//! for this server only. YouTube's own API gives the tracks (a fraction of a second), the latest yt-dlp when it fails, the
//! client's embed when both do.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use laravel::process::{Process, ProcessTimedOut};
use serde_json::Value;
use tokio::sync::Semaphore;

use super::innertube::{self, Track, Visitor};

const FOLDER: &str = "youtube";
/// A video YouTube says is gone is tried again after a day: it may come back. Until then it is missing.
pub(crate) const RETRY: Duration = Duration::from_secs(86_400);
/// googlevideo's addresses last hours: the tracks found are kept in memory well within that.
const TRACKS_AGE: Duration = Duration::from_secs(3_600);
const TIMEOUT: Duration = Duration::from_secs(120);
/// Two tracks MediaSource takes: fragmented MP4, H.264 and AAC.
const FORMAT: &str = "bv*[height<=720][vcodec^=avc1][ext=mp4]+ba[ext=m4a]";
/// The waits before each of the three new tries when YouTube rate-limits yt-dlp; the turn is kept meanwhile, so the others wait too.
const BACKOFF: [Duration; 3] = [Duration::from_secs(5), Duration::from_secs(15), Duration::from_secs(45)];

/// A trailer's video and audio tracks.
#[derive(Clone)]
pub struct Tracks {
    pub video: Track,
    pub audio: Track,
}

/// The YouTube service. Its requests and its background searches share one `State`, so a clone is the same service.
#[derive(Clone)]
pub struct YouTube {
    pub(crate) state: Arc<State>,
}

/// The state of the service, behind the `Arc`: the tools and the folder of the files, and what requests and searches share.
pub(crate) struct State {
    yt_dlp: String,
    transcode_dir: PathBuf,
    /// One yt-dlp at a time for the whole server: cards passed over in a row would otherwise start a burst YouTube rate-limits.
    turn: Semaphore,
    /// The searches under way: a card asked for twice starts one search.
    pub(crate) running: Mutex<HashSet<String>>,
    /// The tracks found within the hour, by YouTube key.
    kept: Mutex<HashMap<String, (Instant, Tracks)>>,
    visitor: Visitor,
}

impl YouTube {
    /// `yt_dlp` is the program the admin configured, `yt-dlp` for the release kept under `transcode_dir`.
    pub fn new(yt_dlp: &str, transcode_dir: &str) -> Self {
        Self {
            state: Arc::new(State {
                yt_dlp: yt_dlp.to_owned(),
                transcode_dir: PathBuf::from(transcode_dir),
                turn: Semaphore::new(1),
                running: Mutex::new(HashSet::new()),
                kept: Mutex::new(HashMap::new()),
                visitor: Visitor::default(),
            }),
        }
    }

    pub(crate) fn dir(&self) -> PathBuf {
        self.state.transcode_dir.join(FOLDER)
    }

    fn gone_mark(&self, key: &str) -> PathBuf {
        self.dir().join(format!("{key}.gone"))
    }

    /// Whether YouTube still serves `key` to embed: its oEmbed answers 401, 403 or 404 for a video not embeddable, private or
    /// removed, and the key is then marked gone for a day. Unknown (network) counts as served.
    pub async fn alive(&self, key: &str) -> bool {
        let mark = self.gone_mark(key);
        if fresh(&mark, RETRY).await {
            return false;
        }
        let url = format!("https://www.youtube.com/oembed?format=json&url=https://www.youtube.com/watch?v={key}");
        let Ok(answer) = laravel::http::client::get(&url).await else { return true };
        if ![401, 403, 404].contains(&answer.status().as_u16()) {
            return true;
        }
        drop(tokio::fs::create_dir_all(self.dir()).await);
        drop(tokio::fs::write(mark, b"").await);
        false
    }

    /// The tracks of `key`: those found within the hour, else YouTube's API's, else yt-dlp's. `Err(true)` when YouTube says
    /// the video is gone (marked for a day), `Err(false)` when neither could get them.
    pub async fn tracks(&self, key: &str) -> Result<Tracks, bool> {
        if let Some(found) = self.find_kept(key) {
            return Ok(found);
        }
        if fresh(&self.gone_mark(key), RETRY).await {
            return Err(true);
        }
        let found = match innertube::tracks(&self.state.visitor, key, false).await {
            Ok((video, audio)) => Ok(Tracks { video, audio }),
            Err(error) => {
                tracing::info!(%error, key, "YouTube's API gave no tracks, yt-dlp");
                self.yt_dlp_tracks(key).await
            }
        };
        match found {
            Ok(tracks) => Ok(self.keep(key, tracks)),
            Err(error) => {
                tracing::warn!(%error, key, "no YouTube video");
                if !gone(&error) {
                    return Err(false);
                }
                drop(tokio::fs::create_dir_all(self.dir()).await);
                drop(tokio::fs::write(self.gone_mark(key), b"").await);
                Err(true)
            }
        }
    }

    fn find_kept(&self, key: &str) -> Option<Tracks> {
        let kept = self.state.kept.lock().unwrap();
        kept.get(key).filter(|(at, _)| at.elapsed() < TRACKS_AGE).map(|(_, tracks)| tracks.clone())
    }

    fn keep(&self, key: &str, tracks: Tracks) -> Tracks {
        let mut kept = self.state.kept.lock().unwrap();
        kept.retain(|_, (at, _)| at.elapsed() < TRACKS_AGE);
        kept.insert(key.to_owned(), (Instant::now(), tracks.clone()));
        tracks
    }

    /// Bytes `start..=end` of a track of `key`, its audio or its video. googlevideo's passing 403 gets a new visitor's tracks once.
    pub async fn relay(&self, key: &str, audio: bool, start: u64, end: u64) -> Result<laravel::axum::body::Bytes, String> {
        let pick = |tracks: &Tracks| if audio { tracks.audio.clone() } else { tracks.video.clone() };
        let tracks = self.tracks(key).await.map_err(|_| format!("no tracks for {key}"))?;
        match innertube::range(&pick(&tracks), start, end).await {
            Err(error) if error.contains("403 Forbidden") => {
                tracing::info!(%error, key, "googlevideo refused a range, new tracks");
                let (video, audio) = innertube::tracks(&self.state.visitor, key, true).await?;
                innertube::range(&pick(&self.keep(key, Tracks { video, audio })), start, end).await
            }
            done => done,
        }
    }

    /// yt-dlp's output for the arguments `args`, run in its turn and tried again three times when rate-limited; else its error.
    /// Run through `laravel::process`, so a test fakes it, and a cancelled request ends it.
    pub(crate) async fn yt_dlp(&self, args: &[&str]) -> Result<String, String> {
        let _turn = self.state.turn.acquire().await.map_err(|e| e.to_string())?;
        let binary = super::ytdlp::binary(&self.state.yt_dlp, &self.dir().join("yt-dlp")).await;
        let mut error = String::new();
        for wait in std::iter::once(Duration::ZERO).chain(BACKOFF) {
            tokio::time::sleep(wait).await;
            let command = std::iter::once(binary.as_str()).chain(args.iter().copied());
            let done = match Process::new(command).timeout(TIMEOUT).run().await {
                Ok(done) => done,
                Err(e) if e.is::<ProcessTimedOut>() => return Err("yt-dlp ran for two minutes".to_owned()),
                Err(e) => return Err(e.to_string()),
            };
            if done.successful() {
                return Ok(done.output().into_owned());
            }
            error = done.error_output().trim().chars().take(500).collect();
            if !limited(&error) {
                break;
            }
            tracing::info!(%error, "YouTube refused yt-dlp, tried again");
        }
        Err(error)
    }

    /// The tracks yt-dlp picks with `FORMAT`, with the addresses and user agent it would download them with.
    async fn yt_dlp_tracks(&self, key: &str) -> Result<Tracks, String> {
        let url = format!("https://www.youtube.com/watch?v={key}");
        let out = self.yt_dlp(&["--no-config", "--no-playlist", "--no-warnings", "-J", "-f", FORMAT, &url]).await?;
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
}

/// Whether the marker at `path` was written less than `within` ago.
pub(crate) async fn fresh(path: &Path, within: Duration) -> bool {
    tokio::fs::metadata(path).await.and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|age| age < within))
}

/// A YouTube id: eleven letters, digits, `-` or `_`.
pub fn valid(key: &str) -> bool {
    key.len() == 11 && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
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

#[cfg(test)]
mod tests {
    use laravel::http::client;
    use laravel::process;
    use laravel::testing::prelude::*;
    use serde_json::{Value, json};

    use crate::testing::{Scratch, fresh_app};

    use super::YouTube;

    const KEY: &str = "nt072CQk-FU";

    /// A player answer with one 720p H.264 video and one MP4 audio, as YouTube's player gives them.
    fn player_answer() -> Value {
        json!({"playabilityStatus": {"status": "OK"}, "streamingData": {"adaptiveFormats": [
            {"mimeType": "video/mp4; codecs=\"avc1.4d401f\"", "height": 720, "bitrate": 2000, "contentLength": "100", "url": "https://video.example/v"},
            {"mimeType": "audio/mp4; codecs=\"mp4a\"", "bitrate": 128000, "contentLength": "10", "url": "https://audio.example/a"}
        ]}})
    }

    #[laravel::test(app = fresh_app)]
    async fn a_track_found_within_the_hour_is_not_asked_for_again(_app: Application) -> laravel::Result<()> {
        let scratch = Scratch::new("kept-tracks");
        let http = client::fake().with("*sw.js_data", "var visitor = \"CgVpc2l0b3I\";").with("*youtubei/v1/player*", player_answer());
        let yt = YouTube::new("yt-dlp", &scratch.0.to_string_lossy());

        assert!(yt.tracks(KEY).await.is_ok());
        assert!(yt.tracks(KEY).await.is_ok());

        // the visitor's page, then the player: once, the second call found its tracks kept
        http.assert_sent_count(2);
        Ok(())
    }

    #[laravel::test(app = fresh_app)]
    async fn a_video_youtube_no_longer_serves_is_marked_gone_and_not_asked_again(_app: Application) -> laravel::Result<()> {
        let scratch = Scratch::new("gone-video");
        let http = client::fake().with("*oembed*", client::response().status(404));
        let yt = YouTube::new("yt-dlp", &scratch.0.to_string_lossy());

        assert!(!yt.alive(KEY).await);
        assert_eq!(yt.tracks(KEY).await.err(), Some(true));

        // the oEmbed check only: the gone video was not asked for its tracks
        http.assert_sent_count(1);
        Ok(())
    }

    #[laravel::test(app = fresh_app)]
    async fn a_video_youtube_still_serves_is_alive_and_not_marked(_app: Application) -> laravel::Result<()> {
        let scratch = Scratch::new("alive-video");
        let http = client::fake().with("*oembed*", client::response().status(200));
        let yt = YouTube::new("yt-dlp", &scratch.0.to_string_lossy());

        assert!(yt.alive(KEY).await);
        assert!(!yt.gone_mark(KEY).exists());
        http.assert_sent_count(1);
        Ok(())
    }

    #[laravel::test(app = fresh_app)]
    async fn yt_dlp_runs_through_the_process_module_and_gives_its_output(_app: Application) -> laravel::Result<()> {
        let scratch = Scratch::new("ytdlp-process");
        // A configured program other than `yt-dlp` is run as it is named: the managed release is not downloaded here.
        let processes = process::fake().with("yt-dlp-test --flat-playlist ytsearch5:x", "abc\t60\tTitle\n");
        let yt = YouTube::new("yt-dlp-test", &scratch.0.to_string_lossy());

        assert_eq!(yt.yt_dlp(&["--flat-playlist", "ytsearch5:x"]).await, Ok("abc\t60\tTitle\n".to_owned()));
        processes.assert_ran("yt-dlp-test --flat-playlist ytsearch5:x");
        Ok(())
    }

    #[laravel::test(app = fresh_app)]
    async fn a_yt_dlp_failure_gives_its_error_output(_app: Application) -> laravel::Result<()> {
        let scratch = Scratch::new("ytdlp-process-error");
        let _processes = process::fake().with("yt-dlp-test *", process::result().error_output("ERROR: unable to download video data\n").exit_code(1));
        let yt = YouTube::new("yt-dlp-test", &scratch.0.to_string_lossy());

        assert_eq!(yt.yt_dlp(&["--no-playlist", "https://example.test/watch"]).await, Err("ERROR: unable to download video data".to_owned()));
        Ok(())
    }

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
}
