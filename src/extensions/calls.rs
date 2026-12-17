//! Where larafin calls its extensions: each function picks the extensions that declare the hook.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use laravel::str::Uuid;
use serde::Serialize;
use serde_json::{Map, Value};

use super::host::{Event, EventKind, Pace, Port, PlaybackDecision, RemoteImage, Request, Response, SubtitleFile, SubtitleInfo, kind_name, language, replace_segments};
use super::{Caller, Extension};
use crate::jellyfin::resources;
use crate::models::{Document, Item};

const ROUTE_BUDGET: Duration = Duration::from_secs(30);
/// A streamed route: the longest gap between two of its writes, and the longest stream in all.
const ROUTE_IDLE: Duration = Duration::from_secs(30);
const STREAM_CAP: Duration = Duration::from_secs(60 * 60);
/// How often a streamed call's pace is checked.
const POLL: Duration = Duration::from_millis(50);
const EVENT_BUDGET: Duration = Duration::from_secs(10);
/// Per item: a detector reads several episodes' frames through ffmpeg.
const SEGMENT_BUDGET: Duration = Duration::from_secs(30 * 60);

/// The epoch only stops running WebAssembly: a host call it waits on (ffmpeg, the database) is cut here.
async fn within<T>(budget: Duration, call: impl Future<Output = wasmtime::Result<T>>) -> wasmtime::Result<T> {
    tokio::time::timeout(budget, call).await.unwrap_or_else(|_| Err(wasmtime::Error::msg(format!("ran past its budget of {budget:?}"))))
}

/// A route's call: until its head goes out it has `budget`; then each gap between two writes may last `idle`, and the
/// stream `STREAM_CAP` in all. A write waiting for the client does not count; the call is dropped once one runs out.
async fn supervise<T>(port: &Port, budget: Duration, idle: Duration, call: impl Future<Output = wasmtime::Result<T>>) -> wasmtime::Result<T> {
    tokio::pin!(call);
    let start = Instant::now();
    loop {
        let (limit, reason) = match *port.pace.lock().unwrap() {
            Pace::Head => (start + budget, format!("ran past its budget of {budget:?}")),
            Pace::Idle(last) if last + idle < start + STREAM_CAP => (last + idle, format!("wrote nothing for {idle:?}")),
            Pace::Idle(_) | Pace::Sending => (start + STREAM_CAP, format!("ran past its cap of {STREAM_CAP:?}")),
        };
        let now = Instant::now();
        if now >= limit {
            return Err(wasmtime::Error::msg(reason));
        }
        tokio::select! {
            result = &mut call => return result,
            _ = tokio::time::sleep((limit - now).min(POLL)) => {}
        }
    }
}

fn failed(extension: &Extension, hook: &str, error: impl std::fmt::Display) {
    tracing::error!(extension = extension.manifest.id, hook, "{error}");
}

/// Chunks a streamed answer holds before its route waits for the client.
const STREAM_CHUNKS: usize = 4;

/// What a route answers: the whole response, or a streamed body whose head went out before the call ended.
pub enum Answer {
    Whole(Response),
    Streamed { status: u16, headers: Vec<(String, String)>, chunks: tokio::sync::mpsc::Receiver<Result<Vec<u8>, String>> },
}

/// `routes`: a request to `/extensions/<id>/api/...`; a trap or an overrun answers 500.
pub async fn handle(extension: Arc<Extension>, caller: Caller, request: Request) -> Answer {
    handle_within(extension, caller, request, ROUTE_BUDGET, ROUTE_IDLE).await
}

pub async fn handle_within(extension: Arc<Extension>, mut caller: Caller, request: Request, budget: Duration, idle: Duration) -> Answer {
    let refused = |status: u16, text: &str| Response { status, headers: vec![("content-type".into(), "text/plain".into())], body: text.as_bytes().to_vec() };
    let hook = if caller.sign_in.is_some() { "login" } else { "routes" };
    if !extension.has(hook) {
        return Answer::Whole(refused(404, "no routes"));
    }
    if extension.server.is_none() {
        return Answer::Whole(refused(404, "no server"));
    }
    caller.locale = request.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case("accept-language")).and_then(|(_, v)| crate::jellyfin::resources::accepted(v)).map(language);
    let (head, opened) = tokio::sync::oneshot::channel();
    let (body, chunks) = tokio::sync::mpsc::channel(STREAM_CHUNKS);
    let port = Arc::new(Port { head: Mutex::new(Some(head)), body: body.clone(), pace: Mutex::new(Pace::Head) });
    caller.stream = Some(port.clone());
    // Its own task: a streamed body outlives the point where the head goes out.
    let mut task = laravel::task::spawn(async move {
        let Some(server) = &extension.server else { return refused(404, "no server") };
        let answer = async {
            let mut hooks = server.instance(caller, Some(budget)).await?;
            hooks.call_handle(&request).await
        };
        match supervise(&port, budget, idle, answer).await {
            Ok(response) => response,
            Err(error) => {
                failed(&extension, hook, format!("{error:#}"));
                // A streamed body ends with the error, so the client sees it cut; a whole answer never reads it.
                let _ = body.send(Err(format!("the extension failed: {error:#}"))).await;
                refused(500, "the extension failed")
            }
        }
    });
    tokio::select! {
        biased;
        Ok((status, headers)) = opened => Answer::Streamed { status, headers, chunks },
        response = &mut task => Answer::Whole(response.unwrap_or_else(|_| refused(500, "the extension failed"))),
    }
}

/// `events`: delivered off the caller's path, one task per extension.
pub fn dispatch(kind: EventKind, user: Option<Uuid>, item: Option<Uuid>, data: impl Serialize) {
    let name = event_name(kind);
    let listeners: Vec<_> = super::with_hook("events").into_iter().filter(|e| e.manifest.events.is_empty() || e.manifest.events.iter().any(|n| n == name)).collect();
    if listeners.is_empty() {
        return;
    }
    let event = Event { kind, user: user.map(|u| u.simple().to_string()), item: item.map(|i| i.simple().to_string()), data: serde_json::to_string(&data).unwrap_or_default() };
    for extension in listeners {
        let event = event.clone();
        laravel::task::spawn(async move {
            let Some(server) = &extension.server else { return };
            let sent = async {
                let mut hooks = server.instance(Caller::default(), Some(EVENT_BUDGET)).await?;
                hooks.call_on_event(&event).await
            };
            if let Err(error) = within(EVENT_BUDGET, sent).await {
                failed(&extension, "events", format!("{error:#}"));
            }
        });
    }
}

/// The WIT name of an event, as a manifest lists it.
pub fn event_name(kind: EventKind) -> &'static str {
    match kind {
        EventKind::PlaybackStart => "playback-start",
        EventKind::PlaybackProgress => "playback-progress",
        EventKind::PlaybackStop => "playback-stop",
        EventKind::ItemAdded => "item-added",
        EventKind::ItemUpdated => "item-updated",
        EventKind::ItemRemoved => "item-removed",
        EventKind::UserCreated => "user-created",
        EventKind::UserDeleted => "user-deleted",
        EventKind::UserSignedIn => "user-signed-in",
        EventKind::LibraryScanned => "library-scanned",
        EventKind::TaskCompleted => "task-completed",
        EventKind::UserDataSaved => "user-data-saved",
    }
}

/// `tasks`: one of the extension's scheduled tasks; `task` is the id its progress is shown under.
pub async fn run_task(extension: &Extension, name: &str, task: &str) -> laravel::Result<()> {
    let server = extension.server.as_ref().filter(|_| extension.has("tasks")).ok_or_else(|| laravel::Error::msg("no tasks"))?;
    let caller = Caller { task: Some(task.to_owned()), ..Caller::default() };
    let mut hooks = server.instance(caller, None).await.map_err(|e| laravel::Error::msg(format!("{e:#}")))?;
    let outcome = hooks.call_run_task(name).await.map_err(|e| laravel::Error::msg(format!("{e:#}")))?;
    outcome.map_err(laravel::Error::msg)
}

/// What a hook receives of an item: its ids, place in its show, length and chapters.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Brief {
    id: String,
    name: String,
    #[serde(rename = "Type")]
    kind: String,
    series_id: Option<String>,
    season_id: Option<String>,
    parent_index_number: Option<i32>,
    index_number: Option<i32>,
    production_year: Option<i32>,
    run_time_ticks: Option<i64>,
    provider_ids: BTreeMap<String, String>,
    series_provider_ids: BTreeMap<String, String>,
    genres: Vec<String>,
    artists: Vec<String>,
    album_artist: Option<String>,
    album: Option<String>,
    chapters: Vec<BriefChapter>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct BriefChapter {
    start_position_ticks: i64,
    name: Option<String>,
}

pub async fn brief(item: &Item) -> laravel::Result<Brief> {
    let chapters = match item.media_id {
        Some(id) => Document::find(id).await?.map(|d| d.data.chapters.clone()).unwrap_or_default(),
        None => Vec::new(),
    };
    let series_provider_ids = match item.series_id {
        Some(id) => Item::find(id).await?.and_then(|s| s.provider_ids.map(|p| p.value().clone())).unwrap_or_default(),
        None => BTreeMap::new(),
    };
    let (album, album_artist) = match item.parent_id.filter(|_| item.kind == "Audio") {
        Some(id) => Item::find(id).await?.map_or((None, None), |a| (Some(a.name.clone()), resources::album_artist_names(&a).first().cloned())),
        None => (None, None),
    };
    let simple = |id: Uuid| id.simple().to_string();
    Ok(Brief {
        id: simple(item.id),
        name: item.name.clone(),
        kind: item.kind.clone(),
        series_id: item.series_id.map(simple),
        season_id: item.parent_id.filter(|_| item.kind == "Episode").map(simple),
        parent_index_number: item.parent_index_number,
        index_number: item.index_number,
        production_year: item.year,
        run_time_ticks: item.duration_ticks,
        provider_ids: item.provider_ids.clone().map(|p| p.value().clone()).unwrap_or_default(),
        series_provider_ids,
        genres: item.genres().get().await?.into_iter().map(|g| g.name).collect(),
        artists: resources::artist_names(item).to_vec(),
        album_artist,
        album,
        chapters: chapters.into_iter().map(|c| BriefChapter { start_position_ticks: (c.start_seconds * 10_000_000.0) as i64, name: c.name }).collect(),
    })
}

/// `segments`: asks each extension for the item's segments and keeps what it answered.
pub async fn detect_segments(item: &Item) -> laravel::Result<usize> {
    let detectors = super::with_hook("segments");
    if detectors.is_empty() {
        return Ok(0);
    }
    let sent = serde_json::to_string(&brief(item).await?)?;
    let mut found = 0;
    for extension in detectors {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let mut hooks = server.instance(Caller::default(), Some(SEGMENT_BUDGET)).await?;
            hooks.call_detect_segments(&sent).await
        };
        match within(SEGMENT_BUDGET, answer).await {
            Ok(Ok(segments)) => {
                found += segments.len();
                replace_segments(&extension.manifest.id, item.id, &segments).await?;
            }
            Ok(Err(error)) => failed(&extension, "segments", error),
            Err(error) => failed(&extension, "segments", format!("{error:#}")),
        }
    }
    Ok(found)
}

pub fn segment_kind_name(kind: super::host::SegmentKind) -> &'static str {
    kind_name(kind)
}

/// Per extension: a subtitle provider answers from the network.
const SUBTITLE_BUDGET: Duration = Duration::from_secs(20);
/// On the path of every `PlaybackInfo`.
const PLAYBACK_BUDGET: Duration = Duration::from_secs(3);

/// `subtitles`: every extension's matches for the item in `language` (ISO 639-2), tagged with the extension's id.
pub async fn search_subtitles(item: &Item, language: &str) -> laravel::Result<Vec<(String, SubtitleInfo)>> {
    let providers = super::with_hook("subtitles");
    if providers.is_empty() {
        return Ok(Vec::new());
    }
    let sent = serde_json::to_string(&brief(item).await?)?;
    let mut found = Vec::new();
    for extension in providers {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let mut hooks = server.instance(Caller::default(), Some(SUBTITLE_BUDGET)).await?;
            hooks.call_search_subtitles(&sent, language).await
        };
        match within(SUBTITLE_BUDGET, answer).await {
            Ok(Ok(list)) => found.extend(list.into_iter().map(|s| (extension.manifest.id.clone(), s))),
            Ok(Err(error)) => failed(&extension, "subtitles", error),
            Err(error) => failed(&extension, "subtitles", format!("{error:#}")),
        }
    }
    Ok(found)
}

/// `subtitles`: the file behind an id `search_subtitles` gave; `None` when the extension is gone or failed.
pub async fn fetch_subtitle(extension: &str, id: &str) -> Option<SubtitleFile> {
    let extension = super::get(extension).filter(|e| e.has("subtitles"))?;
    let server = extension.server.as_ref()?;
    let answer = async {
        let mut hooks = server.instance(Caller::default(), Some(SUBTITLE_BUDGET)).await?;
        hooks.call_fetch_subtitle(id).await
    };
    match within(SUBTITLE_BUDGET, answer).await {
        Ok(Ok(file)) => Some(file),
        Ok(Err(error)) => {
            failed(&extension, "subtitles", error);
            None
        }
        Err(error) => {
            failed(&extension, "subtitles", format!("{error:#}"));
            None
        }
    }
}

/// `playback`: the first extension that refuses or redirects decides; one that fails or runs late lets the stream start.
pub async fn playback_start(item: Uuid, user: Uuid, device: Option<String>) -> PlaybackDecision {
    let (item, user) = (item.simple().to_string(), user.simple().to_string());
    for extension in super::with_hook("playback") {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let mut hooks = server.instance(Caller::default(), Some(PLAYBACK_BUDGET)).await?;
            hooks.call_playback_start(&item, &user, device.as_deref()).await
        };
        match within(PLAYBACK_BUDGET, answer).await {
            Ok(PlaybackDecision::Allow) => {}
            Ok(decision) => return decision,
            Err(error) => failed(&extension, "playback", format!("{error:#}")),
        }
    }
    PlaybackDecision::Allow
}

/// On the path of a play: the videos come from the library or a short list.
const INTROS_BUDGET: Duration = Duration::from_secs(5);

/// `intros`: the videos every extension plays before `item`, in order; one that fails or runs late adds none.
pub async fn intros(item: Uuid, user: Uuid) -> Vec<Uuid> {
    let (item, user) = (item.simple().to_string(), user.simple().to_string());
    let mut found = Vec::new();
    for extension in super::with_hook("intros") {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let mut hooks = server.instance(Caller::default(), Some(INTROS_BUDGET)).await?;
            hooks.call_intros(&item, &user).await
        };
        match within(INTROS_BUDGET, answer).await {
            Ok(Ok(ids)) => found.extend(ids.iter().filter_map(|id| Uuid::parse_str(id).ok())),
            Ok(Err(error)) => failed(&extension, "intros", error),
            Err(error) => failed(&extension, "intros", format!("{error:#}")),
        }
    }
    found
}

/// On the path of a sign-in: a directory server answers over the network.
const AUTH_BUDGET: Duration = Duration::from_secs(10);

/// `auth`: the first extension with an answer decides; one that fails or runs late leaves it to the next, then to larafin.
pub async fn check_password(name: &str, password: &str) -> Option<bool> {
    for extension in super::with_hook("auth") {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let mut hooks = server.instance(Caller::default(), Some(AUTH_BUDGET)).await?;
            hooks.call_check_password(name, password).await
        };
        match within(AUTH_BUDGET, answer).await {
            Ok(Ok(Some(decided))) => return Some(decided),
            Ok(Ok(None)) => {}
            Ok(Err(error)) => failed(&extension, "auth", error),
            Err(error) => failed(&extension, "auth", format!("{error:#}")),
        }
    }
    None
}

/// On the path of a track's lyrics request: a lyrics provider answers over the network.
const LYRICS_BUDGET: Duration = Duration::from_secs(10);
/// A refresh asks each metadata extension for the item's fields and images.
const METADATA_BUDGET: Duration = Duration::from_secs(30);

async fn brief_json(item: &Item) -> laravel::Result<String> {
    Ok(serde_json::to_string(&brief(item).await?)?)
}

/// `lyrics`: the first extension with lyrics for the item answers, LRC or plain text.
pub async fn find_lyrics(item: &Item) -> Option<String> {
    let providers = super::with_hook("lyrics");
    if providers.is_empty() {
        return None;
    }
    let sent = brief_json(item).await.inspect_err(|error| tracing::error!(hook = "lyrics", "{error}")).ok()?;
    for extension in providers {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let mut hooks = server.instance(Caller::default(), Some(LYRICS_BUDGET)).await?;
            hooks.call_find_lyrics(&sent).await
        };
        match within(LYRICS_BUDGET, answer).await {
            Ok(Ok(Some(lyrics))) => return Some(lyrics),
            Ok(Ok(None)) => {}
            Ok(Err(error)) => failed(&extension, "lyrics", error),
            Err(error) => failed(&extension, "lyrics", format!("{error:#}")),
        }
    }
    None
}

/// `metadata`: the partial item JSON each extension gives at a refresh of `item`, with its id; a non-object is logged and dropped.
pub async fn item_metadata(item: &Item) -> Vec<(String, Map<String, Value>)> {
    let mut found = Vec::new();
    let providers = super::with_hook("metadata");
    if providers.is_empty() {
        return found;
    }
    let Ok(sent) = brief_json(item).await else { return found };
    for extension in providers {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let mut hooks = server.instance(Caller::default(), Some(METADATA_BUDGET)).await?;
            hooks.call_item_metadata(&sent).await
        };
        match within(METADATA_BUDGET, answer).await {
            Ok(Ok(Some(json))) => match serde_json::from_str::<Value>(&json) {
                Ok(Value::Object(fields)) => found.push((extension.manifest.id.to_string(), fields)),
                Ok(_) => failed(&extension, "metadata", "not a JSON object"),
                Err(error) => failed(&extension, "metadata", error),
            },
            Ok(Ok(None)) => {}
            Ok(Err(error)) => failed(&extension, "metadata", error),
            Err(error) => failed(&extension, "metadata", format!("{error:#}")),
        }
    }
    found
}

/// `metadata`: the images each extension offers `item` at a refresh.
pub async fn item_images(item: &Item) -> Vec<RemoteImage> {
    let mut found = Vec::new();
    let providers = super::with_hook("metadata");
    if providers.is_empty() {
        return found;
    }
    let Ok(sent) = brief_json(item).await else { return found };
    for extension in providers {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let mut hooks = server.instance(Caller::default(), Some(METADATA_BUDGET)).await?;
            hooks.call_item_images(&sent).await
        };
        match within(METADATA_BUDGET, answer).await {
            Ok(Ok(list)) => found.extend(list),
            Ok(Err(error)) => failed(&extension, "metadata", error),
            Err(error) => failed(&extension, "metadata", format!("{error:#}")),
        }
    }
    found
}
