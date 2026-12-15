//! Where larafin calls its extensions: each function picks the extensions that declare the hook.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use laravel::str::Uuid;
use serde::Serialize;
use serde_json::{Map, Value};

use super::host::{Event, EventKind, PlaybackDecision, RemoteImage, Request, Response, SubtitleFile, SubtitleInfo, kind_name, replace_segments};
use super::{Caller, Extension};
use crate::models::{Document, Item};

const ROUTE_BUDGET: Duration = Duration::from_secs(30);
const EVENT_BUDGET: Duration = Duration::from_secs(10);
/// Per item: a detector reads several episodes' frames through ffmpeg.
const SEGMENT_BUDGET: Duration = Duration::from_secs(30 * 60);

/// The epoch only stops running WebAssembly: a host call it waits on (ffmpeg, the database) is cut here.
async fn within<T>(budget: Duration, call: impl Future<Output = wasmtime::Result<T>>) -> wasmtime::Result<T> {
    tokio::time::timeout(budget, call).await.unwrap_or_else(|_| Err(wasmtime::Error::msg(format!("ran past its budget of {budget:?}"))))
}

fn failed(extension: &Extension, hook: &str, error: impl std::fmt::Display) {
    tracing::error!(extension = extension.manifest.id, hook, "{error}");
}

/// `routes`: a request to `/extensions/<id>/api/...`; a trap or an overrun answers 500.
pub async fn handle(extension: Arc<Extension>, caller: Caller, request: Request) -> Response {
    handle_within(extension, caller, request, ROUTE_BUDGET).await
}

pub async fn handle_within(extension: Arc<Extension>, caller: Caller, request: Request, budget: Duration) -> Response {
    let refused = |status: u16, text: &str| Response { status, headers: vec![("content-type".into(), "text/plain".into())], body: text.as_bytes().to_vec() };
    let hook = if caller.sign_in.is_some() { "login" } else { "routes" };
    if !extension.has(hook) {
        return refused(404, "no routes");
    }
    let Some(server) = &extension.server else { return refused(404, "no server") };
    let answer = async {
        let (mut store, bindings) = server.instance(&extension, caller, Some(budget)).await?;
        bindings.larafin_extension_hooks().call_handle(&mut store, &request).await
    };
    match within(budget, answer).await {
        Ok(response) => response,
        Err(error) => {
            failed(&extension, hook, format!("{error:#}"));
            refused(500, "the extension failed")
        }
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
                let (mut store, bindings) = server.instance(&extension, Caller::default(), Some(EVENT_BUDGET)).await?;
                bindings.larafin_extension_hooks().call_on_event(&mut store, &event).await
            };
            if let Err(error) = within(EVENT_BUDGET, sent).await {
                failed(&extension, "events", format!("{error:#}"));
            }
        });
    }
}

/// The WIT name of an event, as a manifest lists it.
fn event_name(kind: EventKind) -> &'static str {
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
    }
}

/// `tasks`: one of the extension's scheduled tasks; `task` is the id its progress is shown under.
pub async fn run_task(extension: &Extension, name: &str, task: &str) -> laravel::Result<()> {
    let server = extension.server.as_ref().filter(|_| extension.has("tasks")).ok_or_else(|| laravel::Error::msg("no tasks"))?;
    let caller = Caller { task: Some(task.to_owned()), ..Caller::default() };
    let (mut store, bindings) = server.instance(extension, caller, None).await.map_err(|e| laravel::Error::msg(format!("{e:#}")))?;
    let outcome = bindings.larafin_extension_hooks().call_run_task(&mut store, name).await.map_err(|e| laravel::Error::msg(format!("{e:#}")))?;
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
            let (mut store, bindings) = server.instance(&extension, Caller::default(), Some(SEGMENT_BUDGET)).await?;
            bindings.larafin_extension_hooks().call_detect_segments(&mut store, &sent).await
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
            let (mut store, bindings) = server.instance(&extension, Caller::default(), Some(SUBTITLE_BUDGET)).await?;
            bindings.larafin_extension_hooks().call_search_subtitles(&mut store, &sent, language).await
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
        let (mut store, bindings) = server.instance(&extension, Caller::default(), Some(SUBTITLE_BUDGET)).await?;
        bindings.larafin_extension_hooks().call_fetch_subtitle(&mut store, id).await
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
pub async fn playback_start(item: Uuid, user: Uuid) -> PlaybackDecision {
    let (item, user) = (item.simple().to_string(), user.simple().to_string());
    for extension in super::with_hook("playback") {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let (mut store, bindings) = server.instance(&extension, Caller::default(), Some(PLAYBACK_BUDGET)).await?;
            bindings.larafin_extension_hooks().call_playback_start(&mut store, &item, &user).await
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
            let (mut store, bindings) = server.instance(&extension, Caller::default(), Some(INTROS_BUDGET)).await?;
            bindings.larafin_extension_hooks().call_intros(&mut store, &item, &user).await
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
            let (mut store, bindings) = server.instance(&extension, Caller::default(), Some(AUTH_BUDGET)).await?;
            bindings.larafin_extension_hooks().call_check_password(&mut store, name, password).await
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
            let (mut store, bindings) = server.instance(&extension, Caller::default(), Some(LYRICS_BUDGET)).await?;
            bindings.larafin_extension_hooks().call_find_lyrics(&mut store, &sent).await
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

/// `metadata`: the partial item JSON each extension gives at a refresh of `item`; a non-object is logged and dropped.
pub async fn item_metadata(item: &Item) -> Vec<Map<String, Value>> {
    let mut found = Vec::new();
    let providers = super::with_hook("metadata");
    if providers.is_empty() {
        return found;
    }
    let Ok(sent) = brief_json(item).await else { return found };
    for extension in providers {
        let Some(server) = &extension.server else { continue };
        let answer = async {
            let (mut store, bindings) = server.instance(&extension, Caller::default(), Some(METADATA_BUDGET)).await?;
            bindings.larafin_extension_hooks().call_item_metadata(&mut store, &sent).await
        };
        match within(METADATA_BUDGET, answer).await {
            Ok(Ok(Some(json))) => match serde_json::from_str::<Value>(&json) {
                Ok(Value::Object(fields)) => found.push(fields),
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
            let (mut store, bindings) = server.instance(&extension, Caller::default(), Some(METADATA_BUDGET)).await?;
            bindings.larafin_extension_hooks().call_item_images(&mut store, &sent).await
        };
        match within(METADATA_BUDGET, answer).await {
            Ok(Ok(list)) => found.extend(list),
            Ok(Err(error)) => failed(&extension, "metadata", error),
            Err(error) => failed(&extension, "metadata", format!("{error:#}")),
        }
    }
    found
}
