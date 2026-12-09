//! `GET /extensions/scrub-frames/api/sheet?item=&step=&w=`: the item's whole video as one JPEG sheet of small pictures,
//! one every `step` seconds, ten per row, `X-Count` of them. The pictures are kept as a tiny AV1 video per item and size
//! (about 170 KB an hour), made once by the `strips` task, one video at a time; until it is there the answer is 202.

use larafin_sdk::{Extension, LogLevel, Request, Response, host};

struct ScrubFrames;

const COLUMNS: u32 = 10;
/// The strips asked for and not made yet, one `item:step:width` a line.
const QUEUE: &str = "queue";

fn number(request: &Request, name: &str, range: std::ops::RangeInclusive<u32>) -> Result<u32, Response> {
    request.param(name).and_then(|v| v.parse().ok()).filter(|v| range.contains(v)).ok_or_else(|| Response::text(400, name))
}

/// The stored strip: its picture count, little-endian, then the video. Empty when it could not be made.
fn key(wanted: &str) -> String {
    format!("strip:{wanted}")
}

fn sheet(request: &Request) -> Result<Response, Response> {
    let item = request.param("item").filter(|i| i.len() == 32 && i.bytes().all(|b| b.is_ascii_hexdigit())).ok_or_else(|| Response::text(400, "item"))?;
    let wanted = format!("{item}:{}:{}", number(request, "step", 1..=600)?, number(request, "w", 32..=640)?);
    // The media permission reads any file: the item must be one this user may open.
    let seen = host::api(&Request::get(&format!("/Items/{item}"))).map_err(|e| Response::text(502, &e))?;
    if seen.status != 200 {
        return Err(Response::text(404, "not found"));
    }
    match host::get(&key(&wanted)) {
        Some(stored) if stored.len() > 4 => {
            let count = u32::from_le_bytes([stored[0], stored[1], stored[2], stored[3]]);
            let jpeg = host::video_sheet(&stored[4..], count, COLUMNS).map_err(|e| Response::text(500, &e))?;
            let headers = vec![("Content-Type".into(), "image/jpeg".into()), ("X-Count".into(), count.to_string()), ("Cache-Control".into(), "private, max-age=86400".into())];
            Ok(Response { status: 200, headers, body: jpeg })
        }
        Some(_) => Err(Response::text(404, "no pictures for this video")),
        None => {
            let queue = String::from_utf8(host::get(QUEUE).unwrap_or_default()).unwrap_or_default();
            if !queue.lines().any(|l| l == wanted) {
                host::set(QUEUE, format!("{queue}{wanted}\n").as_bytes());
            }
            host::start_task("strips").map_err(|e| Response::text(500, &e))?;
            Ok(Response::text(202, "being made"))
        }
    }
}

/// Makes the queued strips one after the other, until none is left.
fn strips() -> Result<(), String> {
    loop {
        let queue = String::from_utf8(host::get(QUEUE).unwrap_or_default()).unwrap_or_default();
        let Some(wanted) = queue.lines().next().map(str::to_owned) else { return Ok(()) };
        let rest: String = queue.lines().filter(|l| *l != wanted).map(|l| format!("{l}\n")).collect();
        host::set(QUEUE, rest.as_bytes());
        if host::get(&key(&wanted)).is_some() {
            continue;
        }
        let mut parts = wanted.split(':');
        let (Some(item), Some(step), Some(width)) = (parts.next(), parts.next().and_then(|s| s.parse::<f64>().ok()), parts.next().and_then(|w| w.parse().ok())) else { continue };
        let stored = match host::frame_strip(item, step, width) {
            Ok((video, count)) => [count.to_le_bytes().to_vec(), video].concat(),
            Err(e) => {
                host::log(LogLevel::Warn, &format!("no strip for {item}: {e}"));
                Vec::new()
            }
        };
        host::set(&key(&wanted), &stored);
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
