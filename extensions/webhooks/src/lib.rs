//! Posts library additions, and optionally playback and user events, to chat services and a generic webhook.

mod format;

use format::{Entry, Notice};
use larafin_sdk::{Event, EventKind, Extension, LogLevel, Request, host};
use serde::{Deserialize, de::DeserializeOwned};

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

fn send(request: &Request) -> Result<(), String> {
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
