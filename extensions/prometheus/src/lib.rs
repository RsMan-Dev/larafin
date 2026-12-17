//! Prometheus metrics (text format 0.0.4) of the server, at `/extensions/prometheus/api/metrics`. Each metric is read
//! through its own API call; one that fails is left out, flagged by `larafin_scrape_error`, and the others still answer.

use larafin_sdk::serde_json::Value;
use larafin_sdk::{Extension, Request, Response, host};

/// The counts of `/Items/Counts` and the item types they stand for.
const KINDS: [(&str, &str); 9] = [
    ("MovieCount", "Movie"),
    ("SeriesCount", "Series"),
    ("EpisodeCount", "Episode"),
    ("BoxSetCount", "BoxSet"),
    ("ArtistCount", "MusicArtist"),
    ("SongCount", "Audio"),
    ("AlbumCount", "MusicAlbum"),
    ("TrailerCount", "Trailer"),
    ("MusicVideoCount", "MusicVideo"),
];

const METHODS: [&str; 3] = ["DirectPlay", "DirectStream", "Transcode"];

fn api(path: &str) -> Result<Value, String> {
    host::api(&Request::get(path))?.parse()
}

fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
}

fn label(key: &str, value: &str) -> String {
    format!("{{{key}=\"{}\"}}", escape(value))
}

/// A gauge: its HELP and TYPE lines, then one line per sample (`labels` empty when there are none).
fn gauge(out: &mut String, name: &str, help: &str, samples: &[(String, u64)]) {
    out.push_str(&format!("# HELP {name} {help}\n# TYPE {name} gauge\n"));
    for (labels, value) in samples {
        out.push_str(&format!("{name}{labels} {value}\n"));
    }
}

fn len(value: &Value) -> u64 {
    value.as_array().map_or(0, |list| list.len()) as u64
}

fn users(out: &mut String, value: &Value) {
    gauge(out, "larafin_users", "Users of the server.", &[(String::new(), len(value))]);
}

fn items(out: &mut String, value: &Value) {
    let samples: Vec<_> = KINDS.iter().filter_map(|(key, kind)| Some((label("type", kind), value[*key].as_u64()?))).collect();
    gauge(out, "larafin_items", "Items of the server by type.", &samples);
}

fn sessions(out: &mut String, value: &Value) {
    let list: &[Value] = value.as_array().map_or(&[][..], Vec::as_slice);
    gauge(out, "larafin_sessions_active", "Sessions active in the last two minutes.", &[(String::new(), list.len() as u64)]);
    let playing: Vec<&Value> = list.iter().filter(|s| !s["NowPlayingItem"].is_null()).collect();
    let samples: Vec<_> = METHODS
        .iter()
        .map(|method| (label("method", method), playing.iter().filter(|s| s["PlayState"]["PlayMethod"].as_str() == Some(method)).count() as u64))
        .collect();
    gauge(out, "larafin_streams_active", "Playbacks under way by play method.", &samples);
}

fn libraries(out: &mut String, value: &Value) {
    gauge(out, "larafin_libraries", "Libraries of the server.", &[(String::new(), len(value))]);
}

fn info(out: &mut String, value: &Value) {
    if let Some(version) = value["Version"].as_str() {
        gauge(out, "larafin_info", "Version of the server.", &[(label("version", version), 1)]);
    }
}

type Render = fn(&mut String, &Value);

/// Each API read behind the metrics: its source label, its path and the renderer of its answer.
const SOURCES: [(&str, &str, Render); 5] = [
    ("users", "/Users", users),
    ("items", "/Items/Counts", items),
    ("sessions", "/Sessions?ActiveWithinSeconds=120", sessions),
    ("libraries", "/Library/VirtualFolders", libraries),
    ("info", "/System/Info", info),
];

/// A failed read leaves its metric out and sets its `larafin_scrape_error` to 1.
fn page(reads: Vec<(&str, Result<Value, String>, Render)>) -> String {
    let mut out = String::new();
    let mut errors = Vec::new();
    for (source, read, render) in reads {
        errors.push((label("source", source), read.is_err() as u64));
        if let Ok(value) = read {
            render(&mut out, &value);
        }
    }
    gauge(&mut out, "larafin_up", "The server answered the scrape.", &[(String::new(), 1)]);
    gauge(&mut out, "larafin_scrape_error", "Whether the API read of this source failed.", &errors);
    out
}

fn metrics() -> String {
    page(SOURCES.into_iter().map(|(source, path, render)| (source, api(path), render)).collect())
}

/// Seconds the metrics are kept: scrapers asking more often than this read Jellyfin once per window.
const TTL: u32 = 15;

fn cached_metrics() -> String {
    if let Some(text) = host::cache_get("metrics") {
        return text;
    }
    let text = metrics();
    host::cache_put("metrics", &text, TTL);
    text
}

const CONTENT_TYPE: &str = "text/plain; version=0.0.4; charset=utf-8";

struct Prometheus;

impl Extension for Prometheus {
    fn handle(request: Request) -> Response {
        if request.user.is_none() {
            return Response::text(401, "sign in");
        }
        if !host::authenticated_user().is_some_and(|account| account.is_admin) {
            return Response::text(403, "administrators only");
        }
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/metrics") => Response::new(200, CONTENT_TYPE, cached_metrics().into_bytes()),
            _ => Response::text(404, "not found"),
        }
    }
}

larafin_sdk::export!(Prometheus);

#[cfg(test)]
mod tests {
    use super::*;
    use larafin_sdk::serde_json::json;

    #[test]
    fn label_values_are_escaped() {
        assert_eq!(label("version", "a\\b\"c\nd"), r#"{version="a\\b\"c\nd"}"#);
    }

    #[test]
    fn gauge_writes_help_and_type_before_the_samples() {
        let mut out = String::new();
        gauge(&mut out, "larafin_users", "Users of the server.", &[(String::new(), 3)]);
        assert_eq!(out, "# HELP larafin_users Users of the server.\n# TYPE larafin_users gauge\nlarafin_users 3\n");
    }

    #[test]
    fn streams_are_counted_by_play_method() {
        let value = json!([
            {"NowPlayingItem": {"Id": "a"}, "PlayState": {"PlayMethod": "Transcode"}},
            {"NowPlayingItem": {"Id": "b"}, "PlayState": {"PlayMethod": "Transcode"}},
            {"NowPlayingItem": {"Id": "c"}, "PlayState": {"PlayMethod": "DirectPlay"}},
            {"PlayState": {}}
        ]);
        let mut out = String::new();
        sessions(&mut out, &value);
        assert!(out.contains("larafin_sessions_active 4\n"));
        assert!(out.contains("larafin_streams_active{method=\"DirectPlay\"} 1\n"));
        assert!(out.contains("larafin_streams_active{method=\"DirectStream\"} 0\n"));
        assert!(out.contains("larafin_streams_active{method=\"Transcode\"} 2\n"));
    }

    #[test]
    fn items_left_out_when_their_count_is_missing() {
        let mut out = String::new();
        items(&mut out, &json!({"MovieCount": 5, "SeriesCount": 2}));
        assert!(out.contains("larafin_items{type=\"Movie\"} 5\n"));
        assert!(out.contains("larafin_items{type=\"Series\"} 2\n"));
        assert!(!out.contains("Episode"));
    }

    #[test]
    fn info_carries_the_version_as_a_label() {
        let mut out = String::new();
        info(&mut out, &json!({"Version": "1.2.3"}));
        assert!(out.ends_with("larafin_info{version=\"1.2.3\"} 1\n"));
    }

    #[test]
    fn failed_source_is_flagged_and_left_out() {
        let reads: Vec<(&str, Result<Value, String>, Render)> = vec![
            ("users", Ok(json!([{"Id": "a"}, {"Id": "b"}])), users),
            ("items", Err("503".into()), items),
            ("sessions", Ok(json!([])), sessions),
            ("libraries", Ok(json!([])), libraries),
            ("info", Ok(json!({"Version": "1.2.3"})), info),
        ];
        let out = page(reads);
        assert!(out.contains("# HELP larafin_up The server answered the scrape.\n# TYPE larafin_up gauge\nlarafin_up 1\n"));
        assert!(out.contains("# HELP larafin_scrape_error Whether the API read of this source failed.\n# TYPE larafin_scrape_error gauge\n"));
        assert!(out.contains("larafin_scrape_error{source=\"items\"} 1\n"));
        assert!(out.contains("larafin_scrape_error{source=\"users\"} 0\n"));
        assert!(out.contains("larafin_users 2\n"));
        assert!(!out.contains("larafin_items"));
    }

    #[test]
    fn content_type_is_the_0_0_4_text_format() {
        assert_eq!(CONTENT_TYPE, "text/plain; version=0.0.4; charset=utf-8");
    }
}
