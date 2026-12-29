//! `/extensions`: the dashboard's list and settings, the files of each extension's web client, its
//! API (`/extensions/{id}/api/...`, answered by its `routes` hook) and its tasks.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use laravel::axum::body::to_bytes;

use laravel::http::NoContent;
use laravel::http::header::{CONTENT_TYPE, HeaderName, HeaderValue};
use laravel::auth::Auth;
use crate::prelude::*;
use laravel::validation::Valid;
use serde::Serialize;
use serde_json::Value;

use crate::extensions::{self, Caller, HostRequest, Manifest, calls};
use laravel::config::Section;
use crate::config::server::Server;
use crate::config::transcoding::Transcoding;
use crate::models::User;
use crate::policies::AdminPolicy;

/// The largest body an extension's route receives.
const BODY_LIMIT: usize = 16 << 20;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listed {
    #[serde(flatten)]
    manifest: Manifest,
    enabled: bool,
    builtin: bool,
    error: Option<String>,
    server: bool,
    client: bool,
    texts: Vec<String>,
    values: BTreeMap<String, Value>,
    /// The secret settings that hold a value: their `values` come back empty.
    filled: Vec<String>,
}

/// `GET /extensions`
pub async fn index(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<Vec<Listed>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut listed = Vec::new();
    for e in extensions::all() {
        let mut values = extensions::settings(&e.manifest.id).await?;
        let secrets: Vec<String> = e.manifest.settings.iter().filter(|s| s.kind == "secret").map(|s| s.key.clone()).collect();
        let filled: Vec<String> = secrets.iter().filter(|k| values.get(*k).and_then(Value::as_str).is_some_and(|v| !v.is_empty())).cloned().collect();
        for key in secrets {
            values.insert(key, Value::String(String::new()));
        }
        listed.push(Listed {
            values,
            filled,
            manifest: e.manifest.clone(),
            enabled: e.enabled,
            builtin: e.builtin,
            error: e.error.clone(),
            server: e.server.is_some(),
            client: e.client,
            texts: extensions::texts(&e),
        });
    }
    Ok(Json(listed))
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[validate(anyone)]
pub struct Update {
    enabled: Option<bool>,
    values: Option<BTreeMap<String, Value>>,
    /// Secret settings to erase: unlike an empty value, which keeps the saved one.
    clear: Option<Vec<String>>,
}

/// `POST /extensions/{id}`: turns an extension on or off, or saves its settings.
pub async fn update(Authenticated(me): Authenticated<User>, Params(id): Params<String>, Valid(update): Valid<Update>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let extension = extensions::get(&id).ok_or_else(|| laravel::abort(404))?;
    if update.values.is_some() || update.clear.is_some() {
        let current = extensions::settings(&id).await?;
        let values = update.values.unwrap_or_else(|| current.clone());
        let clear = update.clear.unwrap_or_default();
        let secret = |k: &str| extension.manifest.settings.iter().any(|s| s.key == k && s.kind == "secret");
        // An empty secret leaves the saved one in place: the form never receives it.
        let known: BTreeMap<String, Value> = values
            .into_iter()
            .filter(|(k, _)| extension.manifest.settings.iter().any(|s| &s.key == k))
            .filter(|(k, _)| !(clear.contains(k) && secret(k)))
            .map(|(k, v)| {
                let v = if secret(&k) && (v.is_null() || v.as_str() == Some("")) { current.get(&k).cloned().unwrap_or(v) } else { v };
                (k, v)
            })
            .collect();
        extensions::put(&id, extensions::SETTINGS, serde_json::to_vec(&known)?).await?;
    }
    if let Some(enabled) = update.enabled {
        extensions::set_enabled(&id, enabled).await?;
    }
    Ok(NoContent)
}

/// `GET /extensions/{id}/settings`: what its web client may read, `secret` fields left out.
pub async fn settings(Authenticated(_me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<BTreeMap<String, Value>>> {
    let extension = extensions::get(&id).filter(|e| e.enabled).ok_or_else(|| laravel::abort(404))?;
    Ok(Json(extensions::public_settings(&extension).await?))
}

/// `GET /extensions/{id}/{stamp}/{file}`: `client.js` and the modules it imports, `style.css` or a `lang.<language>.yml`,
/// cached for good since the path carries the version: a module's relative imports carry it too.
pub async fn file(Params((id, _stamp, file)): Params<(String, String, String)>) -> laravel::Result<Response> {
    let content_type = match file.as_str() {
        f if extensions::is_module(f) => "text/javascript; charset=utf-8",
        "style.css" => "text/css; charset=utf-8",
        f if extensions::lang_of(f).is_some() => "text/yaml; charset=utf-8",
        _ => return Err(laravel::abort(404)),
    };
    let extension = extensions::get(&id).filter(|e| e.enabled || extensions::lang_of(&file).is_some()).ok_or_else(|| laravel::abort(404))?;
    let bytes = tokio::fs::read(extension.dir.join(&file)).await.map_err(|_| laravel::abort(404))?;
    Ok(laravel::axum::body::Bytes::from(bytes).with_header("content-type", content_type).with_header("cache-control", "public, max-age=31536000, immutable").into_response())
}

/// `ANY /extensions/{id}/api/{*path}`: the request goes to the extension as the signed-in user.
pub async fn call(Authenticated(me): Authenticated<User>, Params((id, path)): Params<(String, String)>, request: Request) -> laravel::Result<Response> {
    let extension = extensions::get(&id).filter(|e| e.enabled).ok_or_else(|| laravel::abort(404))?;
    Box::pin(forward(extension, me, format!("/{path}"), request)).await
}

/// Before routing, as `built_assets`: a path under an active extension's mount (`/user_usage_stats/...`) is the same
/// call as `/extensions/{id}/api`, the signed-in user and the path as sent; any other path goes on to the router.
/// Built out of line and boxed: the caller's frame, held by every request, keeps only a pointer (a debug build overflowed).
#[inline(never)]
pub fn mounted(request: laravel::axum::extract::Request) -> std::pin::Pin<Box<dyn Future<Output = laravel::axum::response::Response> + Send>> {
    Box::pin(async move { mount(laravel::http::Request::from_http(request)).await.unwrap_or_else(|error| error.into_response()).into_http() })
}

async fn mount(request: Request) -> laravel::Result<Response> {
    let extension = extensions::mount_of(request.path()).ok_or_else(|| laravel::abort(404))?;
    let me = crate::jellyfin::auth::user_of(&request).await?.ok_or_else(|| laravel::abort(401))?;
    let path = request.path().trim_start_matches('/').to_owned();
    // Boxed: the state of a call stays out of the stack that every request's future holds.
    Box::pin(forward(extension, me, path, request)).await
}

async fn forward(extension: Arc<extensions::Extension>, me: User, path: String, request: Request) -> laravel::Result<Response> {
    let token = crate::jellyfin::auth::token(&request, true);
    let ip = Some(request.ip());
    let method = request.method().to_string();
    let query = request.uri().query().unwrap_or_default().to_owned();
    let headers = request.headers().iter().filter(|(n, _)| *n != "authorization" && *n != "cookie").filter_map(|(n, v)| Some((n.to_string(), v.to_str().ok()?.to_owned()))).collect();
    // shortcut: a multipart body reaches the extension empty, the framework keeps only its fields; read raw bytes if an extension needs uploads.
    let body = to_bytes(request.into_http().into_body(), BODY_LIMIT).await.map_err(|_| laravel::abort(413))?.to_vec();
    let user = Some(me.id.simple().to_string());
    let sent = HostRequest { method, path, query, headers, body, user };
    let answer = calls::handle(extension, Caller { user: Some(me.id), token, ip, me: Some((me.id, me.name.clone(), me.is_admin)), ..Caller::default() }, sent).await;
    Ok(answered(answer))
}

/// `GET /web/login/{id}/{*path}`: an extension's sign-in pages (hook `login`), open to anyone; the account its
/// `sign-in` chose is signed in once it has answered, unless larafin refuses that account.
pub async fn login(auth: Auth<User>, Params((id, path)): Params<(String, String)>, request: Request) -> laravel::Result<Response> {
    let extension = extensions::get(&id).filter(|e| e.has("login")).ok_or_else(|| laravel::abort(404))?;
    let chosen = Arc::new(Mutex::new(None));
    let ip = request.ip();
    let query = request.uri().query().unwrap_or_default().to_owned();
    let mut headers: Vec<(String, String)> = request.headers().iter().filter(|(n, _)| *n != "authorization" && *n != "cookie").filter_map(|(n, v)| Some((n.to_string(), v.to_str().ok()?.to_owned()))).collect();
    // only its own cookies (`<id>_...`), never larafin's session
    let own = format!("{id}_");
    let cookies: Vec<&str> = request.headers().get_all("cookie").iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';')).map(str::trim).filter(|c| c.starts_with(&own)).collect();
    if !cookies.is_empty() {
        headers.push(("cookie".into(), cookies.join("; ")));
    }
    let sent = HostRequest { method: "GET".into(), path: format!("/{path}"), query, headers, body: Vec::new(), user: None };
    let answer = calls::handle(extension, Caller { sign_in: Some(chosen.clone()), ip: Some(ip), ..Caller::default() }, sent).await;
    let chosen = *chosen.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(id) = chosen {
        let user = User::find(id).await?.ok_or_else(|| laravel::abort(403))?;
        if crate::jellyfin::access::refusal(&user, request.ip()).await?.is_some() {
            return Err(laravel::abort(403));
        }
        auth.login(&user).await?;
    }
    Ok(answered(answer))
}

/// An extension's answer as the HTTP response: a whole body, or a streamed one as its chunks come.
fn answered(answer: calls::Answer) -> Response {
    let (status, headers, mut response) = match answer {
        calls::Answer::Whole(answer) => (answer.status, answer.headers, answer.body.into_response()),
        calls::Answer::Streamed { status, headers, mut chunks } => {
            let body = laravel::stream::stream! {
                while let Some(chunk) = chunks.recv().await {
                    yield chunk;
                }
            };
            (status, headers, laravel::axum::body::Body::from_stream(body).into_response())
        }
    };
    *response.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
    for (name, value) in headers {
        if let (Ok(name), Ok(value)) = (HeaderName::try_from(name), HeaderValue::try_from(value)) {
            // The body's default type is replaced, not joined; other headers such as Set-Cookie may repeat.
            if name == CONTENT_TYPE {
                response.headers_mut().insert(name, value);
            } else {
                response.headers_mut().append(name, value);
            }
        }
    }
    response
}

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
    extensions::get(id).filter(|e| e.enabled && e.may("youtube")).filter(|_| larafin_youtube::valid(key)).map(drop).ok_or_else(|| laravel::abort(404))
}

fn youtube_tools(transcoding: &Transcoding) -> larafin_youtube::Tools {
    larafin_youtube::Tools::new(&transcoding.yt_dlp, &transcoding.transcode_dir)
}

/// `GET /extensions/{id}/youtube/{key}`: the type and size of the video and audio tracks of the YouTube video `key`, for an
/// extension with the `youtube` permission; 404 when YouTube says it is gone, 503 when neither its API nor yt-dlp answered.
pub async fn youtube(Authenticated(_me): Authenticated<User>, Params((id, key)): Params<(String, String)>, transcoding: Section<Transcoding>) -> laravel::Result<Response> {
    youtube_allowed(&id, &key)?;
    match larafin_youtube::tracks(&key, &youtube_tools(&transcoding)).await {
        Ok(t) => Ok(Json(Tracks { video: TrackInfo { mime: t.video.mime, size: t.video.size }, audio: TrackInfo { mime: t.audio.mime, size: t.audio.size } }).into_response()),
        Err(true) => Err(laravel::abort(404)),
        Err(false) => Ok(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// `GET /extensions/{id}/youtube/{key}/{track}` with `Range: bytes=a-b`: those bytes of its `video` or `audio` track, relayed
/// from googlevideo, `RANGE_MAX` at most.
pub async fn youtube_track(Authenticated(_me): Authenticated<User>, Params((id, key, track)): Params<(String, String, String)>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<Response> {
    youtube_allowed(&id, &key)?;
    let audio = match track.as_str() {
        "audio" => true,
        "video" => false,
        _ => return Err(laravel::abort(404)),
    };
    let tools = youtube_tools(&transcoding);
    let tracks = larafin_youtube::tracks(&key, &tools).await.map_err(|_| laravel::abort(404))?;
    let size = if audio { tracks.audio.size } else { tracks.video.size };
    let mime = if audio { tracks.audio.mime } else { tracks.video.mime };
    let (start, end) = request.header("range").and_then(|r| byte_range(r, size)).ok_or_else(|| laravel::abort(416))?;
    let bytes = larafin_youtube::relay(&key, audio, start, end, &tools).await.map_err(|error| {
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

pub async fn youtube_trailer(me: Authenticated<User>, Params((id, item)): Params<(String, String)>, laravel::http::Query(only): laravel::http::Query<Remote>, server: Section<Server>, transcoding: Section<Transcoding>) -> laravel::Result<Response> {
    extensions::get(&id).filter(|e| e.enabled && e.may("youtube")).ok_or_else(|| laravel::abort(404))?;
    let found = crate::jellyfin::api::extras::visible(&me.0, &item).await?;
    let own = crate::models::Item::query()
        .filter(crate::models::Item::owner_id.eq(found.id) & crate::models::Item::extra_type.eq("Trailer") & crate::jellyfin::api::items::visible(&me.0).await?)
        .order_by(crate::models::Item::sort_name)
        .first()
        .await?;
    if let Some(own) = own.filter(|_| only.remote.unwrap_or(0) == 0) {
        return Ok(format!("local:{}", own.id.simple()).into_response());
    }
    let language = crate::jellyfin::api::metadata::language(&server).await?;
    let tools = youtube_tools(&transcoding);
    let mut trailers = found.remote_trailers.as_deref().map_or(vec![], |t| t.to_vec());
    trailers.sort_by_key(|t| !t.language.as_deref().is_some_and(|l| language.starts_with(l)));
    for trailer in trailers {
        if let Some(key) = youtube_key(&trailer.url)
            && larafin_youtube::alive(key, &tools).await
        {
            return Ok(key.to_owned().into_response());
        }
    }
    youtube_search(me, Params((id, item)), server, transcoding).await
}

/// The video id of a YouTube watch, embed or short link.
fn youtube_key(url: &str) -> Option<&str> {
    let rest = ["v=", "/embed/", "youtu.be/"].iter().find_map(|m| url.split_once(m).map(|(_, r)| r))?;
    rest.get(..11).filter(|k| larafin_youtube::valid(k))
}

/// `GET /extensions/{id}/youtube/search/{item}`: a trailer YouTube's search finds for an item, as its key; 202 while it
/// searches, 404 when nothing fits.
pub async fn youtube_search(Authenticated(me): Authenticated<User>, Params((id, item)): Params<(String, String)>, server: Section<Server>, transcoding: Section<Transcoding>) -> laravel::Result<Response> {
    extensions::get(&id).filter(|e| e.enabled && e.may("youtube")).ok_or_else(|| laravel::abort(404))?;
    let item = crate::jellyfin::api::extras::visible(&me, &item).await?;
    let french = crate::jellyfin::api::metadata::language(&server).await?.starts_with("fr");
    let words = match (item.kind == "Series", french) {
        (true, true) => "série bande annonce",
        (true, false) => "series trailer",
        (false, true) => "bande annonce",
        (false, false) => "trailer",
    };
    let query = format!("{} {words}", item.year.map(|y| y.to_string()).unwrap_or_default());
    let titles = std::iter::once(item.name.clone()).chain(item.original_title.clone()).collect();
    match larafin_youtube::search(&item.id.simple().to_string(), titles, query, &youtube_tools(&transcoding)).await {
        larafin_youtube::Found::Key(key) => Ok(key.into_response()),
        larafin_youtube::Found::Coming => Ok(StatusCode::ACCEPTED.into_response()),
        larafin_youtube::Found::Missing => Err(laravel::abort(404)),
    }
}

/// `POST /extensions/{id}/tasks/{name}`: runs one of the extension's tasks in the background.
pub async fn run_task(Authenticated(me): Authenticated<User>, Params((id, name)): Params<(String, String)>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let extension = extensions::get(&id).filter(|e| e.manifest.tasks.iter().any(|t| t.name == name)).ok_or_else(|| laravel::abort(404))?;
    laravel::task::spawn(extensions::run_task(extension, name));
    Ok(NoContent)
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
