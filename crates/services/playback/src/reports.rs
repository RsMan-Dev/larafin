//! What a session reports of its playback: what it plays, its position and pauses, the start and stop lines, and the resume thresholds.

use laravel::cache;
use laravel::prelude::*;

use larafin_db::{Activity, Item, Resume, User};
use larafin_sessions::{PlayState, Playing, QueueItem};

/// Jellyfin's ValidatePlayMethod: a transcode without a running job of the play session plays direct.
pub async fn valid_method(state: &mut PlayState, play_session: Option<&str>) -> laravel::Result<()> {
    if state.play_method.as_deref() != Some("Transcode") {
        return Ok(());
    }
    let running = match play_session {
        Some(session) => larafin_hls::active(session).await?,
        None => false,
    };
    if !running {
        state.play_method = Some("DirectPlay".to_owned());
    }
    Ok(())
}

/// Keeps what the caller's session plays for `/Sessions`; Jellyfin stops a playback silent for 5 minutes.
pub async fn playing(request: &Request, item: &Item, state: PlayState) -> laravel::Result<()> {
    store_playing(request, item, state, Vec::new(), None).await
}

/// The seconds a paused playback still counts as watched, for the scheduled tasks.
const PAUSE_WATCHED: i64 = 15 * 60;

/// As `playing`, with the queue and the PlaylistItemId the report carried.
pub async fn store_playing(request: &Request, item: &Item, state: PlayState, queue: Vec<QueueItem>, playlist_item_id: Option<String>) -> laravel::Result<()> {
    let session = larafin_accounts::session(request).await?.id;
    let at = laravel::now().timestamp();
    let before: Option<Playing> = if state.is_paused { cache::get(&larafin_sessions::key(session, "playing")).await? } else { None };
    let paused_at = state.is_paused.then(|| before.and_then(|b| b.paused_at).unwrap_or(at.as_second()));
    let now = Playing { item: item.id, state, checked_in: at.to_string(), queue, playlist_item_id, paused_at };
    cache::put(&larafin_sessions::key(session, "playing"), now, 5.minutes()).await?;
    // A pause left behind keeps reporting: past a while, nobody watches.
    if paused_at.is_none_or(|since| at.as_second() - since < PAUSE_WATCHED) {
        crate::watched::note_playback().await?;
    }
    Ok(())
}

/// The caller's session plays nothing anymore.
pub async fn forget_playing(request: &Request) -> laravel::Result<()> {
    cache::forget(&larafin_sessions::key(larafin_accounts::session(request).await?.id, "playing")).await?;
    Ok(())
}

/// Jellyfin's start or stop line: the series or first artist before the name, then the device of the request.
pub async fn log(user: &User, item: &Item, request: &Request, stopped: bool) -> laravel::Result<()> {
    let media = match item.media_type() {
        kind @ ("Audio" | "Video") => kind,
        _ => "",
    };
    // Jellyfin logs other starts as "Playback" and drops their stops.
    let kind = match (media, stopped) {
        ("", true) => return Ok(()),
        ("", false) => "Playback".to_owned(),
        (media, true) => format!("{media}PlaybackStopped"),
        (media, false) => format!("{media}Playback"),
    };
    let mut name = item.name.clone();
    if let Some(series) = item.series_id.filter(|_| item.kind == "Episode")
        && let Some(series) = Item::find(series).await? {
            name = format!("{} - {name}", series.name);
        }
    if let Some(artist) = item.artists.as_ref().and_then(|a| a.first()) {
        name = format!("{artist} - {name}");
    }
    let device = larafin_accounts::device(request).await?.device_name;
    let key = if stopped { "UserStoppedPlayingItemWithValues" } else { "UserStartedPlayingItemWithValues" };
    Activity::log(&kind, larafin_server_text::server(key, &[&user.name, &name, &device]).await?, None, Some(user.id), Some(item.id)).await
}

/// The server's resume thresholds, Jellyfin's defaults for any not set.
pub async fn resume() -> laravel::Result<Resume> {
    let system = laravel::resolve::<larafin_preferences::Preferences>().await?.section("system").await?;
    let d = Resume::default();
    let n = |key: &str, fallback: i64| system[key].as_i64().unwrap_or(fallback);
    Ok(Resume {
        min_pct: n("MinResumePct", d.min_pct),
        max_pct: n("MaxResumePct", d.max_pct),
        min_duration_seconds: n("MinResumeDurationSeconds", d.min_duration_seconds),
        min_audiobook_minutes: n("MinAudiobookResume", d.min_audiobook_minutes),
        max_audiobook_minutes: n("MaxAudiobookResume", d.max_audiobook_minutes),
    })
}
