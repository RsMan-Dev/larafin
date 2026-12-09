//! `GET /extensions/scrub-frames/api/frame?item=&t=&w=`: one small JPEG of the item's video at `t` seconds,
//! made on each call and kept by the browser only: nothing is stored on the server.

use larafin_sdk::{Extension, Request, Response, host};

struct ScrubFrames;

fn frame(request: &Request) -> Result<Response, Response> {
    let item = request.param("item").filter(|i| i.len() == 32 && i.bytes().all(|b| b.is_ascii_hexdigit())).ok_or_else(|| Response::text(400, "item"))?;
    let seconds = request.param("t").and_then(|t| t.parse::<f64>().ok()).filter(|t| t.is_finite() && *t >= 0.0).ok_or_else(|| Response::text(400, "t"))?;
    let width = request.param("w").and_then(|w| w.parse::<u32>().ok()).unwrap_or(192);
    // The media permission reads any file: the item must be one this user may open.
    let seen = host::api(&Request::get(&format!("/Items/{item}"))).map_err(|e| Response::text(502, &e))?;
    if seen.status != 200 {
        return Err(Response::text(404, "not found"));
    }
    let jpeg = host::frame_image(&item, seconds, width).map_err(|e| Response::text(500, &e))?;
    Ok(Response { status: 200, headers: vec![("Content-Type".into(), "image/jpeg".into()), ("Cache-Control".into(), "private, max-age=86400".into())], body: jpeg })
}

impl Extension for ScrubFrames {
    fn handle(request: Request) -> Response {
        match (request.method.as_str(), request.path.as_str()) {
            ("GET", "/frame") => frame(&request).unwrap_or_else(|e| e),
            _ => Response::text(404, "not found"),
        }
    }
}

larafin_sdk::export!(ScrubFrames);
