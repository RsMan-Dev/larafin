//! YouTube's Innertube API, the one its own apps call: a trailer's streams and a search, without yt-dlp.

use std::path::Path;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use laravel::stream::StreamExt;
use tokio::io::AsyncWriteExt;

use crate::prelude::*;

const UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
const PLAYER: &str = "https://www.youtube.com/youtubei/v1/player?prettyPrint=false";
const SEARCH: &str = "https://www.youtube.com/youtubei/v1/search?prettyPrint=false";
/// Ranges of a stream: YouTube refuses a whole adaptive stream in one request past a few megabytes.
const CHUNK: u64 = 4_000_000;
/// Ranges asked at once: one connection to googlevideo is slower than the link, and the first hover waits for the whole file.
const PARALLEL: usize = 4;
const MAX_STREAM: u64 = 1 << 30;
const VISITOR_AGE: Duration = Duration::from_secs(12 * 3600);
const MERGE: Duration = Duration::from_secs(120);

/// The visitor id of the web page, kept for hours: a fresh one is asked for when the player refuses.
static VISITOR: Mutex<Option<(Instant, String)>> = Mutex::new(None);

struct Stream {
    url: String,
    size: u64,
    height: u64,
    bitrate: u64,
}

/// Downloads the trailer of `key` into `<dir>/<key>.mp4`, through `<key>.part.mp4`.
pub async fn download(dir: &Path, key: &str, ffmpeg: &str) -> Result<(), String> {
    tokio::fs::create_dir_all(dir).await.map_err(|e| e.to_string())?;
    match attempt(dir, key, ffmpeg, false).await {
        // googlevideo's 403 passes: a new visitor's player answer gives other stream addresses.
        Err(error) if error.contains("403 Forbidden") => {
            tracing::info!(%error, key, "YouTube refused a stream, asked again");
            attempt(dir, key, ffmpeg, true).await
        }
        done => done,
    }
}

async fn attempt(dir: &Path, key: &str, ffmpeg: &str, renew: bool) -> Result<(), String> {
    let start = Instant::now();
    let (video, audio) = formats(&player(key, renew).await?)?;
    let asked = start.elapsed().as_millis();
    let (v, a, part) = (dir.join(format!("{key}.v.part")), dir.join(format!("{key}.a.part")), dir.join(format!("{key}.part.mp4")));
    let done = async {
        tokio::try_join!(fetch(&video, &v), fetch(&audio, &a))?;
        let fetched = start.elapsed().as_millis();
        merge(ffmpeg, &v, &a, &part).await?;
        tokio::fs::rename(&part, dir.join(format!("{key}.mp4"))).await.map_err(|e| e.to_string())?;
        tracing::info!(key, asked, fetched, merged = start.elapsed().as_millis(), bytes = video.size + audio.size, "YouTube's API download done");
        Ok(())
    }
    .await;
    drop(tokio::fs::remove_file(&v).await);
    drop(tokio::fs::remove_file(&a).await);
    if done.is_err() {
        drop(tokio::fs::remove_file(&part).await);
    }
    done
}

/// Up to five lines `key\tseconds\ttitle\n` for the videos of a search, each with a length; an error when there are none.
pub async fn search(query: &str) -> Result<String, String> {
    let body = json!({"context": {"client": {"clientName": "WEB", "clientVersion": "2.20260708.00.00", "hl": "en"}}, "query": query, "params": "EgIQAQ%3D%3D"});
    let answer = laravel::http::client::post(SEARCH)
        .header("User-Agent", "Mozilla/5.0")
        .header("X-YouTube-Client-Name", "1")
        .header("X-YouTube-Client-Version", "2.20260708.00.00")
        .json(body)
        .timeout(30.seconds())
        .ensure_successful()
        .await
        .map_err(|e| e.to_string())?;
    let lines = results(&answer.json::<Value>().map_err(|e| e.to_string())?);
    if lines.is_empty() {
        return Err(format!("no video for {query:?}"));
    }
    Ok(lines)
}

async fn visitor(renew: bool) -> Result<String, String> {
    let cached = VISITOR.lock().unwrap().clone();
    if let Some((at, id)) = cached
        && !renew
        && at.elapsed() < VISITOR_AGE
    {
        return Ok(id);
    }
    let page = laravel::http::client::get("https://www.youtube.com/sw.js_data").header("User-Agent", UA).timeout(30.seconds()).ensure_successful().await.map_err(|e| e.to_string())?;
    let id = visitor_of(&page.text()).ok_or("no visitor id in sw.js_data")?;
    *VISITOR.lock().unwrap() = Some((Instant::now(), id.clone()));
    Ok(id)
}

/// The first quoted string starting with `Cg` and longer than that, as the regex `"(Cg[^"]+)"` finds it.
fn visitor_of(sw: &str) -> Option<String> {
    sw.split('"').skip(1).step_by(2).find(|s| s.len() > 2 && s.starts_with("Cg")).map(str::to_owned)
}

/// The player answer for `key`; a refusal for a bot check or a login gets one retry with a new visitor.
async fn player(key: &str, renew: bool) -> Result<Value, String> {
    let first = request_player(key, &visitor(renew).await?).await?;
    if !blocked(&first) {
        return Ok(first);
    }
    request_player(key, &visitor(true).await?).await
}

async fn request_player(key: &str, visitor: &str) -> Result<Value, String> {
    let body = json!({
        "context": {"client": {"clientName": "VISIONOS", "clientVersion": "1.02", "deviceMake": "Apple", "deviceModel": "RealityDevice17,1", "userAgent": UA, "osName": "visionOS", "osVersion": "26.5.23O471", "hl": "en"}},
        "videoId": key, "contentCheckOk": true, "racyCheckOk": true
    });
    let answer = laravel::http::client::post(PLAYER)
        .header("User-Agent", UA)
        .header("X-YouTube-Client-Name", "101")
        .header("X-YouTube-Client-Version", "1.02")
        .header("X-Goog-Visitor-Id", visitor)
        .header("Origin", "https://www.youtube.com")
        .json(body)
        .timeout(30.seconds())
        .ensure_successful()
        .await
        .map_err(|e| e.to_string())?;
    answer.json::<Value>().map_err(|e| e.to_string())
}

fn blocked(player: &Value) -> bool {
    let status = &player["playabilityStatus"];
    status["status"] == "LOGIN_REQUIRED" || status["reason"].as_str().is_some_and(|reason| reason.contains("bot"))
}

fn mime(format: &Value) -> &str {
    format["mimeType"].as_str().unwrap_or_default()
}

fn stream(format: &Value) -> Option<Stream> {
    let size = format["contentLength"].as_str()?.parse::<u64>().ok().filter(|size| (1..=MAX_STREAM).contains(size))?;
    Some(Stream {
        url: format["url"].as_str()?.to_owned(),
        size,
        height: format["height"].as_u64().unwrap_or(0),
        bitrate: format["bitrate"].as_u64().unwrap_or(0),
    })
}

/// The video (H.264 MP4, 720p at most, the tallest then the fattest) and the audio (MP4, the fattest) of a player answer.
fn formats(player: &Value) -> Result<(Stream, Stream), String> {
    let status = player["playabilityStatus"]["status"].as_str().unwrap_or_default();
    if status != "OK" {
        return Err(format!("not playable: {status}"));
    }
    let formats = player["streamingData"]["adaptiveFormats"].as_array().ok_or("no adaptiveFormats")?;
    let video = formats
        .iter()
        .filter(|f| mime(f).starts_with("video/mp4") && mime(f).contains("avc1") && f["height"].as_u64().is_some_and(|h| h <= 720))
        .filter_map(stream)
        .max_by_key(|s| (s.height, s.bitrate))
        .ok_or("no 720p H.264 stream")?;
    let audio = formats.iter().filter(|f| mime(f).starts_with("audio/mp4")).filter_map(stream).max_by_key(|s| s.bitrate).ok_or("no audio/mp4 stream")?;
    Ok((video, audio))
}

/// Writes the stream in order, `PARALLEL` ranges asked at once; each answer must be 2xx and as long as the range asked for.
async fn fetch(stream: &Stream, path: &Path) -> Result<(), String> {
    let mut file = tokio::fs::File::create(path).await.map_err(|e| e.to_string())?;
    let ranges = (0..stream.size).step_by(CHUNK as usize).map(|start| (start, start.saturating_add(CHUNK).min(stream.size) - 1));
    let mut parts = laravel::stream::iter(ranges.map(|(start, end)| range(stream, start, end))).buffered(PARALLEL);
    while let Some(bytes) = parts.next().await {
        file.write_all(&bytes?).await.map_err(|e| e.to_string())?;
    }
    file.flush().await.map_err(|e| e.to_string())
}

async fn range(stream: &Stream, start: u64, end: u64) -> Result<laravel::axum::body::Bytes, String> {
    let url = format!("{}&range={start}-{end}", stream.url);
    let answer = laravel::http::client::get(url).header("User-Agent", UA).timeout(60.seconds()).ensure_successful().await.map_err(|e| e.to_string())?;
    let bytes = answer.bytes().clone();
    if bytes.len() as u64 != end - start + 1 {
        return Err(format!("range {start}-{end} came with {} bytes", bytes.len()));
    }
    Ok(bytes)
}

async fn merge(ffmpeg: &str, video: &Path, audio: &Path, out: &Path) -> Result<(), String> {
    let mut command = tokio::process::Command::new(ffmpeg);
    command
        .args(["-v", "error", "-y", "-i"])
        .arg(video)
        .args(["-i"])
        .arg(audio)
        .args(["-map", "0:v:0", "-map", "1:a:0", "-c", "copy", "-movflags", "+faststart"])
        .arg(out)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let done = tokio::time::timeout(MERGE, command.output()).await.map_err(|_| "ffmpeg ran for two minutes".to_owned())?.map_err(|e| e.to_string())?;
    if done.status.success() {
        return Ok(());
    }
    let error: String = String::from_utf8_lossy(&done.stderr).trim().chars().take(500).collect();
    Err(format!("ffmpeg {}: {error}", done.status))
}

/// `"2:26"` is 146 seconds, `"1:02:03"` is 3723.
fn seconds(text: &str) -> Option<u64> {
    text.split(':').try_fold(0u64, |total, part| total.checked_mul(60)?.checked_add(part.parse().ok()?))
}

fn results(value: &Value) -> String {
    let mut lines = Vec::new();
    walk(value, &mut lines);
    lines.truncate(5);
    lines.concat()
}

fn walk(value: &Value, lines: &mut Vec<String>) {
    if let Some(video) = value.get("videoRenderer") {
        lines.extend(line(video));
    }
    match value {
        Value::Object(map) => map.values().for_each(|child| walk(child, lines)),
        Value::Array(items) => items.iter().for_each(|child| walk(child, lines)),
        _ => {}
    }
}

fn line(video: &Value) -> Option<String> {
    let key = video["videoId"].as_str()?;
    let length = seconds(video["lengthText"]["simpleText"].as_str()?)?;
    let title: String = video["title"]["runs"].as_array()?.iter().filter_map(|run| run["text"].as_str()).collect();
    Some(format!("{key}\t{length}\t{}\n", title.replace(['\t', '\n'], " ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visitor_is_the_first_quoted_cg_string() {
        let sw = r#"var a="x";b="CgtWaXNpdG9yIiYx%3D";c="Cg";"#;
        assert_eq!(visitor_of(sw).as_deref(), Some("CgtWaXNpdG9yIiYx%3D"));
        assert_eq!(visitor_of(r#"x="none""#), None);
    }

    #[test]
    fn picks_720p_avc1_and_the_fattest_mp4_audio() {
        let player = json!({"playabilityStatus": {"status": "OK"}, "streamingData": {"adaptiveFormats": [
            {"mimeType": "video/mp4; codecs=\"avc1.640028\"", "height": 1080, "bitrate": 9000, "contentLength": "100", "url": "v1080"},
            {"mimeType": "video/mp4; codecs=\"avc1.4d401f\"", "height": 720, "bitrate": 2000, "contentLength": "100", "url": "v720"},
            {"mimeType": "video/webm; codecs=\"vp9\"", "height": 720, "bitrate": 3000, "contentLength": "100", "url": "vp9"},
            {"mimeType": "video/mp4; codecs=\"avc1.4d401f\"", "height": 720, "bitrate": 4000, "contentLength": "100"},
            {"mimeType": "audio/mp4; codecs=\"mp4a\"", "bitrate": 128000, "contentLength": "10", "url": "a128"},
            {"mimeType": "audio/mp4; codecs=\"mp4a\"", "bitrate": 160000, "contentLength": "10", "url": "a160"},
            {"mimeType": "audio/webm", "bitrate": 999999, "contentLength": "10", "url": "webm"}
        ]}});
        let (video, audio) = formats(&player).unwrap();
        assert_eq!((video.url.as_str(), audio.url.as_str()), ("v720", "a160"));
    }

    #[test]
    fn a_refused_player_is_an_error() {
        assert!(formats(&json!({"playabilityStatus": {"status": "ERROR"}})).is_err());
    }

    #[test]
    fn lengths_in_minutes_and_hours() {
        assert_eq!(seconds("2:26"), Some(146));
        assert_eq!(seconds("1:02:03"), Some(3723));
        assert_eq!(seconds("abc"), None);
    }

    #[test]
    fn search_results_come_from_nested_video_renderers() {
        let answer = json!({"contents": [{"sections": [{"items": [
            {"videoRenderer": {"videoId": "aaaaaaaaaaa", "title": {"runs": [{"text": "Bande "}, {"text": "annonce"}]}, "lengthText": {"simpleText": "2:26"}}},
            {"videoRenderer": {"videoId": "bbbbbbbbbbb", "title": {"runs": [{"text": "No length"}]}}},
            {"videoRenderer": {"videoId": "ccccccccccc", "title": {"runs": [{"text": "Hour"}]}, "lengthText": {"simpleText": "1:02:03"}}}
        ]}]}]});
        assert_eq!(results(&answer), "aaaaaaaaaaa\t146\tBande annonce\nccccccccccc\t3723\tHour\n");
    }
}
