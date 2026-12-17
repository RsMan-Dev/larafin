//! Posts library additions, and optionally playback and user events, to chat services and a generic webhook.

mod format;
mod jellyfin;

use format::{Entry, Notice};
use jellyfin::{Context, ItemDto, ServerInfo, SessionInfo, User};
use larafin_sdk::{Event, EventKind, Extension, LogLevel, Request, host};
use serde::{Deserialize, de::DeserializeOwned};
use std::time::SystemTime;

#[derive(Deserialize)]
struct Settings {
    #[serde(default)]
    public_url: String,
    #[serde(default = "yes")]
    added: bool,
    #[serde(default)]
    playback: bool,
    #[serde(default)]
    users: bool,
    #[serde(default)]
    discord_url: String,
    #[serde(default)]
    slack_url: String,
    #[serde(default)]
    ntfy_url: String,
    #[serde(default)]
    gotify_url: String,
    #[serde(default)]
    gotify_token: String,
    #[serde(default)]
    telegram_token: String,
    #[serde(default)]
    telegram_chat: String,
    #[serde(default)]
    generic_url: String,
    #[serde(default)]
    jellyfin_url: String,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Scanned {
    #[serde(default)]
    added: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Listing {
    items: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Named {
    name: String,
}

fn api<T: DeserializeOwned>(path: &str) -> Result<T, String> {
    host::api(&Request::get(path))?.parse()
}

/// The messages of an event; the Jellyfin API is asked for what they show.
fn notices_for(event: &Event, settings: &Settings) -> Result<Vec<Notice>, String> {
    let base = format::base(&settings.public_url);
    match event.kind {
        EventKind::LibraryScanned if settings.added => {
            let scanned: Scanned = serde_json::from_str(&event.data).map_err(|e| e.to_string())?;
            let mut entries = Vec::new();
            for chunk in scanned.added.chunks(50) {
                let path = format!("/Items?Ids={}&Fields=Overview,ProviderIds,ProductionYear&EnableImages=false", chunk.join(","));
                entries.extend(api::<Listing>(&path)?.items);
            }
            Ok(format::library(&entries, base))
        }
        EventKind::PlaybackStart | EventKind::PlaybackStop if settings.playback => {
            let (Some(user), Some(item)) = (&event.user, &event.item) else { return Ok(Vec::new()) };
            let verb = if matches!(event.kind, EventKind::PlaybackStart) { "started" } else { "stopped" };
            let name: Named = api(&format!("/Users/{user}"))?;
            let entry: Entry = api(&format!("/Items/{item}"))?;
            Ok(vec![format::playback(verb, &name.name, &entry, base)])
        }
        EventKind::UserCreated | EventKind::UserSignedIn if settings.users => {
            let Some(user) = &event.user else { return Ok(Vec::new()) };
            let name: Named = api(&format!("/Users/{user}"))?;
            let verb = if matches!(event.kind, EventKind::UserCreated) { "created" } else { "signed in" };
            Ok(vec![format::account(verb, &name.name)])
        }
        _ => Ok(Vec::new()),
    }
}

/// The request for the Jellyfin Webhook plugin's body, for the events it covers; none while `jellyfin_url` is empty.
fn jellyfin_request(event: &Event, settings: &Settings) -> Result<Option<Request>, String> {
    let item = match &event.item {
        Some(item) if !settings.jellyfin_url.is_empty() => item,
        _ => return Ok(None),
    };
    let (user, base, session) = match event.kind {
        EventKind::ItemAdded => (None, String::new(), None),
        EventKind::PlaybackStart | EventKind::PlaybackProgress | EventKind::PlaybackStop | EventKind::UserDataSaved => {
            let Some(id) = &event.user else { return Ok(None) };
            let user: User = api(&format!("/Users/{id}"))?;
            let session = match event.kind {
                EventKind::UserDataSaved => None,
                _ => {
                    let sessions: Vec<SessionInfo> = api("/Sessions")?;
                    jellyfin::session_of(&sessions, id, item).cloned()
                }
            };
            (Some(user), format!("/Users/{id}"), session)
        }
        _ => return Ok(None),
    };
    let entry: ItemDto = api(&format!("{base}/Items/{item}"))?;
    let series = match entry.series_id.as_deref() {
        Some(series) if matches!(entry.kind.as_str(), "Season" | "Episode") => Some(api::<ItemDto>(&format!("{base}/Items/{series}"))?),
        _ => None,
    };
    let mut server: ServerInfo = api("/System/Info/Public")?;
    server.url = format::base(&settings.public_url).unwrap_or_default().to_owned();
    let position = serde_json::from_str::<i64>(&event.data).ok();
    let reason = serde_json::from_str::<String>(&event.data).ok();
    let context = Context {
        user: user.as_ref(),
        series: series.as_ref(),
        session: session.as_ref(),
        position,
        reason: reason.as_deref(),
        server: &server,
        now: SystemTime::now(),
        offset: host::utc_offset(),
    };
    let payload = jellyfin::body(&event.kind, &entry, context);
    let mut request = Request::get(&settings.jellyfin_url);
    request.method = "POST".into();
    request.body = serde_json::to_vec(&payload).map_err(|e| e.to_string())?;
    Ok(Some(request.with_header("Content-Type", "text/plain; charset=utf-8")))
}

fn send(request: &Request) -> Result<(), String> {
    if request.path.starts_with("https://api.telegram.org/") {
        let body: serde_json::Value = serde_json::from_slice(&request.body).map_err(|e| e.to_string())?;
        let key = format!("telegram:{}", body["chat_id"].as_str().unwrap_or_default());
        if !host::wait_turn(&key, 1, 1, 20) {
            return Err("Telegram busy: no turn within 20 s".into());
        }
    }
    let answer = host::fetch(request)?;
    if (200..300).contains(&answer.status) { Ok(()) } else { Err(format!("HTTP {}", answer.status)) }
}

struct Webhooks;

impl Extension for Webhooks {
    fn on_event(event: Event) {
        let kind = format::kind_name(&event.kind);
        let settings: Settings = match larafin_sdk::settings() {
            Ok(settings) => settings,
            Err(e) => return host::log(LogLevel::Warn, &format!("{kind}: settings: {e}")),
        };
        match jellyfin_request(&event, &settings) {
            Ok(Some(request)) => {
                if let Err(e) = send(&request) {
                    host::log(LogLevel::Warn, &format!("{kind}: jellyfin: {e}"));
                }
            }
            Ok(None) => {}
            Err(e) => host::log(LogLevel::Warn, &format!("{kind}: jellyfin: {e}")),
        }
        let notices = match notices_for(&event, &settings) {
            Ok(notices) => notices,
            Err(e) => return host::log(LogLevel::Warn, &format!("{kind}: {e}")),
        };
        for notice in notices {
            for (service, request) in format::requests(&settings, &event, &notice) {
                if let Err(e) = send(&request) {
                    host::log(LogLevel::Warn, &format!("{kind}: {service}: {e}"));
                }
            }
        }
    }
}

larafin_sdk::export!(Webhooks);
