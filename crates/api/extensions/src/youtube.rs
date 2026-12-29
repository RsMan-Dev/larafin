//! The trailers YouTube serves, for the extensions with the `youtube` permission.

use laravel::container::Inject;
use laravel::http::header::{CONTENT_TYPE, HeaderValue};
use laravel::prelude::*;
use serde::Serialize;

use larafin_db::User;
use larafin_json::Json;
use larafin_youtube::YouTube;

/// A track of a YouTube video as the client's MediaSource needs it before asking its ranges.
#[derive(Serialize)]
pub struct TrackInfo {
    mime: String,
    size: u64,
}

#[derive(Serialize)]
pub struct Tracks {
    video: TrackInfo,
    audio: TrackInfo,
}

/// The largest range relayed at once: googlevideo refuses big single requests, and the client asks ahead in small steps.
const RANGE_MAX: u64 = 4_000_000;

fn youtube_allowed(id: &str, key: &str) -> laravel::Result<()> {
    larafin_extensions::get(id).filter(|e| e.enabled && e.may("youtube")).filter(|_| larafin_youtube::valid(key)).map(drop).ok_or_else(|| laravel::abort(404))
}

/// `GET /extensions/{id}/youtube/{key}`: the type and size of the video and audio tracks of the YouTube video `key`, for an
/// extension with the `youtube` permission; 404 when YouTube says it is gone, 503 when neither its API nor yt-dlp answered.
pub async fn youtube(Authenticated(_me): Authenticated<User>, Params((id, key)): Params<(String, String)>, videos: Inject<YouTube>) -> laravel::Result<Response> {
    youtube_allowed(&id, &key)?;
    match videos.tracks(&key).await {
        Ok(t) => Ok(Json(Tracks { video: TrackInfo { mime: t.video.mime, size: t.video.size }, audio: TrackInfo { mime: t.audio.mime, size: t.audio.size } }).into_response()),
        Err(true) => Err(laravel::abort(404)),
        Err(false) => Ok(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// `GET /extensions/{id}/youtube/{key}/{track}` with `Range: bytes=a-b`: those bytes of its `video` or `audio` track, relayed
/// from googlevideo, `RANGE_MAX` at most.
pub async fn youtube_track(Authenticated(_me): Authenticated<User>, Params((id, key, track)): Params<(String, String, String)>, videos: Inject<YouTube>, request: Request) -> laravel::Result<Response> {
    youtube_allowed(&id, &key)?;
    let audio = match track.as_str() {
        "audio" => true,
        "video" => false,
        _ => return Err(laravel::abort(404)),
    };
    let tracks = videos.tracks(&key).await.map_err(|_| laravel::abort(404))?;
    let size = if audio { tracks.audio.size } else { tracks.video.size };
    let mime = if audio { tracks.audio.mime } else { tracks.video.mime };
    let (start, end) = request.header("range").and_then(|r| byte_range(r, size)).ok_or_else(|| laravel::abort(416))?;
    let bytes = videos.relay(&key, audio, start, end).await.map_err(|error| {
        tracing::warn!(%error, key, "YouTube range not relayed");
        laravel::abort(502)
    })?;
    let mut response = (StatusCode::PARTIAL_CONTENT, bytes).into_response();
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_str(&mime).map_err(|_| laravel::abort(502))?);
    headers.insert(laravel::http::header::CONTENT_RANGE, HeaderValue::from_str(&format!("bytes {start}-{end}/{size}")).map_err(|_| laravel::abort(502))?);
    headers.insert(laravel::http::header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=3600"));
    Ok(response)
}

/// `bytes=a-b` or `bytes=a-` within `size`, cut to `RANGE_MAX` bytes.
fn byte_range(header: &str, size: u64) -> Option<(u64, u64)> {
    let (start, end) = header.strip_prefix("bytes=")?.split_once('-')?;
    let start: u64 = start.trim().parse().ok()?;
    let end = if end.trim().is_empty() { size - 1 } else { end.trim().parse::<u64>().ok()?.min(size - 1) };
    (start <= end && start < size).then(|| (start, end.min(start + RANGE_MAX - 1)))
}

/// `GET /extensions/{id}/youtube/trailer/{item}`: the trailer to play for a movie or series: `local:<id>` for a trailer file
/// of its own; else as its YouTube key, the first of its TMDB trailers YouTube still serves, those in the server's metadata
/// language first, else the one its search finds; 202 while it searches, 404 when there is none.
/// `?remote=1` on the trailer route: the item's own file would not play, its YouTube trailer is wanted.
#[laravel::query]
#[derive(schemars::JsonSchema)]
pub struct Remote {
    remote: Option<u8>,
}

pub async fn youtube_trailer(me: Authenticated<User>, Params((id, item)): Params<(String, String)>, laravel::http::Query(only): laravel::http::Query<Remote>, videos: Inject<YouTube>) -> laravel::Result<Response> {
    larafin_extensions::get(&id).filter(|e| e.enabled && e.may("youtube")).ok_or_else(|| laravel::abort(404))?;
    let found = larafin_item_query::extras::visible(&me.0, &item).await?;
    let own = larafin_db::Item::query()
        .filter(larafin_db::Item::owner_id.eq(found.id) & larafin_db::Item::extra_type.eq("Trailer") & larafin_item_query::api_access::visible(&me.0).await?)
        .order_by(larafin_db::Item::sort_name)
        .first()
        .await?;
    if let Some(own) = own.filter(|_| only.remote.unwrap_or(0) == 0) {
        return Ok(format!("local:{}", own.id.simple()).into_response());
    }
    let language = larafin_metadata::language().await?;
    let mut trailers = found.remote_trailers.as_deref().map_or(vec![], |t| t.to_vec());
    trailers.sort_by_key(|t| !t.language.as_deref().is_some_and(|l| language.starts_with(l)));
    for trailer in trailers {
        if let Some(key) = youtube_key(&trailer.url)
            && videos.alive(key).await
        {
            return Ok(key.to_owned().into_response());
        }
    }
    youtube_search(me, Params((id, item)), videos).await
}

/// The video id of a YouTube watch, embed or short link.
fn youtube_key(url: &str) -> Option<&str> {
    let rest = ["v=", "/embed/", "youtu.be/"].iter().find_map(|m| url.split_once(m).map(|(_, r)| r))?;
    rest.get(..11).filter(|k| larafin_youtube::valid(k))
}

/// `GET /extensions/{id}/youtube/search/{item}`: a trailer YouTube's search finds for an item, as its key; 202 while it
/// searches, 404 when nothing fits.
pub async fn youtube_search(Authenticated(me): Authenticated<User>, Params((id, item)): Params<(String, String)>, videos: Inject<YouTube>) -> laravel::Result<Response> {
    larafin_extensions::get(&id).filter(|e| e.enabled && e.may("youtube")).ok_or_else(|| laravel::abort(404))?;
    let item = larafin_item_query::extras::visible(&me, &item).await?;
    let french = larafin_metadata::language().await?.starts_with("fr");
    let words = match (item.kind == "Series", french) {
        (true, true) => "série bande annonce",
        (true, false) => "series trailer",
        (false, true) => "bande annonce",
        (false, false) => "trailer",
    };
    let query = format!("{} {words}", item.year.map(|y| y.to_string()).unwrap_or_default());
    let titles = std::iter::once(item.name.clone()).chain(item.original_title.clone()).collect();
    match videos.search(&item.id.simple().to_string(), titles, query).await {
        larafin_youtube::Found::Key(key) => Ok(key.into_response()),
        larafin_youtube::Found::Coming => Ok(StatusCode::ACCEPTED.into_response()),
        larafin_youtube::Found::Missing => Err(laravel::abort(404)),
    }
}

#[cfg(test)]
mod youtube_tests {
    #[test]
    fn a_youtube_key_is_read_from_watch_embed_and_short_links() {
        assert_eq!(super::youtube_key("https://www.youtube.com/watch?v=nY7vu0EKWZI&t=3"), Some("nY7vu0EKWZI"));
        assert_eq!(super::youtube_key("https://www.youtube.com/embed/nY7vu0EKWZI"), Some("nY7vu0EKWZI"));
        assert_eq!(super::youtube_key("https://youtu.be/nY7vu0EKWZI"), Some("nY7vu0EKWZI"));
        assert_eq!(super::youtube_key("https://vimeo.com/123"), None);
    }
}
