//! YouTube's Innertube API, the one its own apps call: a trailer's streams and a search, without yt-dlp.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use laravel::time::ToSpan;
use serde_json::{Value, json};

const UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15";
const PLAYER: &str = "https://www.youtube.com/youtubei/v1/player?prettyPrint=false";
const SEARCH: &str = "https://www.youtube.com/youtubei/v1/search?prettyPrint=false";
const MAX_STREAM: u64 = 1 << 30;
const VISITOR_AGE: Duration = Duration::from_secs(12 * 3600);

/// The visitor id of the web page, kept for hours: a fresh one is asked for when the player refuses. The service holds one.
#[derive(Default)]
pub struct Visitor(Mutex<Option<(Instant, String)>>);

/// One track of a trailer as googlevideo serves it, to this server's address only: its type for the client's MediaSource.
#[derive(Clone)]
pub struct Track {
    pub url: String,
    pub size: u64,
    /// `video/mp4; codecs="avc1.4d401f"`, as MediaSource takes it.
    pub mime: String,
    pub ua: String,
    height: u64,
    bitrate: u64,
}

impl Track {
    pub fn new(url: String, size: u64, mime: String, ua: String) -> Self {
        Self { url, size, mime, ua, height: 0, bitrate: 0 }
    }
}

/// The video and audio tracks of `key`; a new visitor's player answer when `renew`.
pub async fn tracks(cache: &Visitor, key: &str, renew: bool) -> Result<(Track, Track), String> {
    formats(&player(cache, key, renew).await?)
}

/// Bytes `start..=end` of `track`: the answer must be 2xx and as long as the range asked for.
pub async fn range(track: &Track, start: u64, end: u64) -> Result<laravel::axum::body::Bytes, String> {
    let url = format!("{}&range={start}-{end}", track.url);
    let answer = laravel::http::client::get(url).header("User-Agent", track.ua.as_str()).timeout(60.seconds()).ensure_successful().await.map_err(|e| e.to_string())?;
    let bytes = answer.bytes().clone();
    if bytes.len() as u64 != end - start + 1 {
        return Err(format!("range {start}-{end} came with {} bytes", bytes.len()));
    }
    Ok(bytes)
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

async fn visitor(cache: &Visitor, renew: bool) -> Result<String, String> {
    let cached = cache.0.lock().unwrap().clone();
    if let Some((at, id)) = cached
        && !renew
        && at.elapsed() < VISITOR_AGE
    {
        return Ok(id);
    }
    let page = laravel::http::client::get("https://www.youtube.com/sw.js_data").header("User-Agent", UA).timeout(30.seconds()).ensure_successful().await.map_err(|e| e.to_string())?;
    let id = visitor_of(&page.text()).ok_or("no visitor id in sw.js_data")?;
    *cache.0.lock().unwrap() = Some((Instant::now(), id.clone()));
    Ok(id)
}

/// The first quoted string starting with `Cg` and longer than that, as the regex `"(Cg[^"]+)"` finds it.
fn visitor_of(sw: &str) -> Option<String> {
    sw.split('"').skip(1).step_by(2).find(|s| s.len() > 2 && s.starts_with("Cg")).map(str::to_owned)
}

/// The player answer for `key`; a refusal for a bot check or a login gets one retry with a new visitor.
async fn player(cache: &Visitor, key: &str, renew: bool) -> Result<Value, String> {
    let first = request_player(key, &visitor(cache, renew).await?).await?;
    if !blocked(&first) {
        return Ok(first);
    }
    request_player(key, &visitor(cache, true).await?).await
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

fn stream(format: &Value) -> Option<Track> {
    let size = format["contentLength"].as_str()?.parse::<u64>().ok().filter(|size| (1..=MAX_STREAM).contains(size))?;
    Some(Track {
        url: format["url"].as_str()?.to_owned(),
        size,
        mime: mime(format).to_owned(),
        ua: UA.to_owned(),
        height: format["height"].as_u64().unwrap_or(0),
        bitrate: format["bitrate"].as_u64().unwrap_or(0),
    })
}

/// The video (H.264 MP4, 720p at most, the tallest then the fattest) and the audio (MP4: the original, never an auto-dub,
/// then without range compression, then the fattest) of a player answer.
fn formats(player: &Value) -> Result<(Track, Track), String> {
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
    // Auto-dubbed videos carry a track per language, the original being the default one.
    let rank = |f: &Value| (f["audioTrack"]["audioIsDefault"].as_bool().unwrap_or(true), !f["isDrc"].as_bool().unwrap_or(false));
    let audio = formats
        .iter()
        .filter(|f| mime(f).starts_with("audio/mp4"))
        .filter_map(|f| stream(f).map(|s| (rank(f), s)))
        .max_by_key(|(rank, s)| (*rank, s.bitrate))
        .map(|(_, s)| s)
        .ok_or("no audio/mp4 stream")?;
    Ok((video, audio))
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
    fn an_auto_dubbed_video_plays_its_original_track() {
        let track = |id: &str, default: bool, drc: bool, bitrate: u64| json!({"mimeType": "audio/mp4", "bitrate": bitrate, "contentLength": "10", "url": format!("{id}{}", if drc { "drc" } else { "" }), "isDrc": drc, "audioTrack": {"id": format!("{id}.4"), "audioIsDefault": default}});
        let video = json!({"mimeType": "video/mp4; codecs=\"avc1\"", "height": 720, "bitrate": 1, "contentLength": "100", "url": "v"});
        let player = json!({"playabilityStatus": {"status": "OK"}, "streamingData": {"adaptiveFormats": [video, track("it", false, false, 140), track("en-US", true, true, 150), track("en-US", true, false, 130), track("fr-FR", false, false, 135)]}});
        assert_eq!(formats(&player).unwrap().1.url, "en-US");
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

    #[test]
    fn a_bot_check_blocks_the_player() {
        assert!(blocked(&json!({"playabilityStatus": {"status": "ERROR", "reason": "Sign in to confirm you're not a bot"}})));
    }

    #[test]
    fn a_login_wall_blocks_the_player() {
        assert!(blocked(&json!({"playabilityStatus": {"status": "LOGIN_REQUIRED"}})));
    }

    #[test]
    fn a_playable_video_is_not_blocked() {
        assert!(!blocked(&json!({"playabilityStatus": {"status": "OK"}})));
    }

    #[test]
    fn a_player_without_playability_is_an_error() {
        assert!(formats(&json!({})).is_err());
    }

    #[test]
    fn a_player_without_adaptive_formats_is_an_error() {
        let player = json!({"playabilityStatus": {"status": "OK"}, "streamingData": {}});
        assert_eq!(formats(&player).err().as_deref(), Some("no adaptiveFormats"));
    }

    #[test]
    fn a_video_without_h264_is_an_error() {
        let player = json!({"playabilityStatus": {"status": "OK"}, "streamingData": {"adaptiveFormats": [
            {"mimeType": "video/webm; codecs=\"vp9\"", "height": 720, "bitrate": 3000, "contentLength": "100", "url": "vp9"},
            {"mimeType": "audio/mp4; codecs=\"mp4a\"", "bitrate": 128000, "contentLength": "10", "url": "a"}
        ]}});
        assert_eq!(formats(&player).err().as_deref(), Some("no 720p H.264 stream"));
    }

    #[test]
    fn a_video_above_720p_is_not_picked() {
        let player = json!({"playabilityStatus": {"status": "OK"}, "streamingData": {"adaptiveFormats": [
            {"mimeType": "video/mp4; codecs=\"avc1.640028\"", "height": 1080, "bitrate": 9000, "contentLength": "100", "url": "v1080"},
            {"mimeType": "audio/mp4; codecs=\"mp4a\"", "bitrate": 128000, "contentLength": "10", "url": "a"}
        ]}});
        assert_eq!(formats(&player).err().as_deref(), Some("no 720p H.264 stream"));
    }

    #[test]
    fn a_video_without_an_mp4_audio_is_an_error() {
        let player = json!({"playabilityStatus": {"status": "OK"}, "streamingData": {"adaptiveFormats": [
            {"mimeType": "video/mp4; codecs=\"avc1.4d401f\"", "height": 720, "bitrate": 2000, "contentLength": "100", "url": "v"},
            {"mimeType": "audio/webm", "bitrate": 128000, "contentLength": "10", "url": "a"}
        ]}});
        assert_eq!(formats(&player).err().as_deref(), Some("no audio/mp4 stream"));
    }

    #[test]
    fn a_stream_of_no_bytes_is_refused() {
        assert!(stream(&json!({"contentLength": "0", "url": "u"})).is_none());
    }

    #[test]
    fn a_stream_of_exactly_the_limit_is_kept() {
        assert!(stream(&json!({"contentLength": MAX_STREAM.to_string(), "url": "u"})).is_some());
    }

    #[test]
    fn a_stream_longer_than_the_limit_is_refused() {
        assert!(stream(&json!({"contentLength": (MAX_STREAM + 1).to_string(), "url": "u"})).is_none());
    }

    #[test]
    fn a_stream_without_an_address_is_refused() {
        assert!(stream(&json!({"contentLength": "10"})).is_none());
    }

    #[test]
    fn an_empty_length_has_no_seconds() {
        assert_eq!(seconds(""), None);
    }

    #[test]
    fn a_length_of_zero_is_zero_seconds() {
        assert_eq!(seconds("0:00"), Some(0));
    }

    #[test]
    fn an_answer_without_videos_gives_no_lines() {
        assert_eq!(results(&json!({"contents": []})), "");
    }

    #[test]
    fn a_search_keeps_five_videos_at_most() {
        let renderer = |n: u32| json!({"videoRenderer": {"videoId": format!("{n:011}"), "title": {"runs": [{"text": "Any"}]}, "lengthText": {"simpleText": "1:00"}}});
        let answer = json!({"items": (1..=6).map(renderer).collect::<Vec<_>>()});
        assert_eq!(results(&answer).lines().count(), 5);
    }

    #[test]
    fn an_empty_page_has_no_visitor() {
        assert_eq!(visitor_of(""), None);
    }
}
