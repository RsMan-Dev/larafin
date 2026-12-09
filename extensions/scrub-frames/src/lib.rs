//! `GET /extensions/scrub-frames/api/sheet?item=`: the item's whole video as one JPEG sheet of small pictures, one every
//! `step` seconds (a setting), ten per row, `X-Count` of them. The pictures are kept as a tiny AV1 video per item and size
//! (about 170 KB an hour), made once by the `strips` task, one video at a time; until it is there the answer is 202.

use std::time::{SystemTime, UNIX_EPOCH};

use larafin_sdk::{Extension, LogLevel, Request, Response, host, serde_json};

struct ScrubFrames;

const COLUMNS: u32 = 10;
/// One key per strip asked for and not made yet, so that concurrent asks never overwrite each other.
const WANTED: &str = "want:";
/// A failed strip is tried again after a day: the file may come back, ffmpeg may be fixed.
const RETRY_SECONDS: u64 = 86_400;

/// `item:step:width`, the settings bounded as the client bounds them.
fn wanted(item: &str) -> String {
    let settings: serde_json::Value = serde_json::from_str(&host::settings()).unwrap_or_default();
    let number = |key: &str, default: u64, range: std::ops::RangeInclusive<u64>| settings[key].as_u64().filter(|v| range.contains(v)).unwrap_or(default);
    format!("{item}:{}:{}", number("step", 10, 1..=600), number("width", 160, 32..=640))
}

/// The stored strip: its picture count, little-endian, then the video.
fn key(wanted: &str) -> String {
    format!("strip:{wanted}")
}

/// When the strip last failed, in Unix seconds.
fn failed(wanted: &str) -> String {
    format!("failed:{wanted}")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn sheet(request: &Request) -> Result<Response, Response> {
    let item = request.param("item").filter(|i| i.len() == 32 && i.bytes().all(|b| b.is_ascii_hexdigit())).ok_or_else(|| Response::text(400, "item"))?;
    // The media permission reads any file: the item must be one this user may open.
    let seen = host::api(&Request::get(&format!("/Items/{item}"))).map_err(|e| Response::text(502, &e))?;
    if seen.status != 200 {
        return Err(Response::text(404, "not found"));
    }
    let wanted = wanted(&item);
    if let Some(stored) = host::get(&key(&wanted)).filter(|s| s.len() > 4) {
        let count = u32::from_le_bytes([stored[0], stored[1], stored[2], stored[3]]);
        let jpeg = host::video_sheet(&stored[4..], count, COLUMNS).map_err(|e| Response::text(500, &e))?;
        let headers = vec![("Content-Type".into(), "image/jpeg".into()), ("X-Count".into(), count.to_string()), ("Cache-Control".into(), "private, max-age=86400".into())];
        return Ok(Response { status: 200, headers, body: jpeg });
    }
    let at = host::get(&failed(&wanted)).and_then(|t| String::from_utf8(t).ok()?.parse::<u64>().ok());
    if at.is_some_and(|at| now() < at + RETRY_SECONDS) {
        return Err(Response::text(404, "no pictures for this video"));
    }
    host::set(&format!("{WANTED}{wanted}"), &[]);
    host::start_task("strips").map_err(|e| Response::text(500, &e))?;
    Ok(Response::text(202, "being made"))
}

/// Makes the strips asked for one after the other, until none is left.
fn strips() -> Result<(), String> {
    loop {
        let asked = host::keys(WANTED);
        if asked.is_empty() {
            return Ok(());
        }
        for ask in asked {
            let wanted = &ask[WANTED.len()..];
            let mut parts = wanted.split(':');
            if let (Some(item), Some(step), Some(width)) = (parts.next(), parts.next().and_then(|s| s.parse::<f64>().ok()), parts.next().and_then(|w| w.parse().ok()))
                && host::get(&key(wanted)).is_none()
            {
                match host::frame_strip(item, step, width) {
                    Ok((video, count)) => {
                        host::set(&key(wanted), &[count.to_le_bytes().to_vec(), video].concat());
                        host::delete(&failed(wanted));
                    }
                    Err(e) => {
                        host::log(LogLevel::Warn, &format!("no strip for {item}: {e}"));
                        host::set(&failed(wanted), now().to_string().as_bytes());
                    }
                }
            }
            host::delete(&ask);
        }
    }
}

impl Extension for ScrubFrames {
    fn handle(request: Request) -> Response {
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/sheet") => sheet(&request).unwrap_or_else(|e| e),
            _ => Response::text(404, "not found"),
        }
    }

    fn run_task(name: String) -> Result<(), String> {
        match name.as_str() {
            "strips" => strips(),
            _ => Err(format!("no task `{name}`")),
        }
    }
}

larafin_sdk::export!(ScrubFrames);
