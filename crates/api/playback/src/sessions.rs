//! The reports of a session: an item started, its position moved, stopped, and the ping that keeps its encodings alive.

use laravel::container::Inject;
use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use larafin_db::{Event, Playback, User, UserItem};
use larafin_extensions::EventKind;
use larafin_link::Links;
use larafin_playback::{forget_playing, log, resume, store_playing};

use crate::report::{Report, save};

/// `POST /sessions/playing`: the item started.
pub async fn start(Authenticated(user): Authenticated<User>, input: ValidRequest<Report>) -> laravel::Result<NoContent> {
    let (report, request) = input.into_parts();
    let item = save(&user, &report, Event::Start).await?;
    for other in larafin_sessions::session_users(&request).await? {
        UserItem::record(other, &item, Playback { position_ms: None, audio_stream_index: None, subtitle_stream_index: None, event: Event::Start, resume: resume().await? }).await?;
    }
    larafin_extensions::dispatch(EventKind::PlaybackStart, Some(user.id), Some(item.id), report.position_ticks);
    larafin_extensions::dispatch(EventKind::UserDataSaved, Some(user.id), Some(item.id), "PlaybackStart");
    store_playing(&request, &item, report.state().await?, report.now_playing_queue.unwrap_or_default(), report.playlist_item_id).await?;
    log(&user, &item, &request, false).await?;
    Ok(NoContent)
}

/// `POST /sessions/playing/progress`: the position moved.
pub async fn progress(Authenticated(user): Authenticated<User>, links: Inject<Links>, input: ValidRequest<Report>) -> laravel::Result<NoContent> {
    let (report, request) = input.into_parts();
    if let Some(session) = &report.play_session_id {
        larafin_hls::touch(session).await?;
    }
    let item = save(&user, &report, Event::Progress).await?;
    if let Ok(device) = larafin_accounts::device(&request).await {
        let behind = match report.play_session_id.as_deref() {
            Some(session) => larafin_hls::encoding_behind(session).await?,
            None => false,
        };
        let verdict = links.report(&device.device_id, report.position_ticks, report.is_paused, behind);
        if verdict.is_some_and(|v| v.restart) {
            if let Some(session) = &report.play_session_id {
                links.end(session);
            }
            let sent = larafin_sessions::restart(device.id, user.id, item.id.simple().to_string(), report.position_ticks, report.media_source_id.clone(), report.audio_stream_index, report.subtitle_stream_index).await?;
            tracing::warn!(device = %device.device_id, sent, "stream restarted at its cap");
        } else if links.back_to_direct(&device.device_id) {
            if let Some(session) = &report.play_session_id {
                links.end(session);
            }
            let sent = larafin_sessions::restart(device.id, user.id, item.id.simple().to_string(), report.position_ticks, report.media_source_id.clone(), report.audio_stream_index, report.subtitle_stream_index).await?;
            tracing::warn!(device = %device.device_id, sent, "stream restarted as stored");
        }
    }
    larafin_extensions::dispatch(EventKind::PlaybackProgress, Some(user.id), Some(item.id), report.position_ticks);
    larafin_extensions::dispatch(EventKind::UserDataSaved, Some(user.id), Some(item.id), "PlaybackProgress");
    store_playing(&request, &item, report.state().await?, report.now_playing_queue.unwrap_or_default(), report.playlist_item_id).await?;
    Ok(NoContent)
}

/// `POST /sessions/playing/stopped`: the item was left, so it may count as played.
pub async fn stopped(Authenticated(user): Authenticated<User>, links: Inject<Links>, input: ValidRequest<Report>) -> laravel::Result<NoContent> {
    if let Some(session) = input.play_session_id.clone() {
        larafin_hls::stop(&larafin_hls::Owner { device: None, session: Some(session) }).await?;
    }
    let item = save(&user, &input, Event::Stop).await?;
    larafin_extensions::dispatch(EventKind::PlaybackStop, Some(user.id), Some(item.id), input.position_ticks);
    larafin_extensions::dispatch(EventKind::UserDataSaved, Some(user.id), Some(item.id), "PlaybackFinished");
    if let Ok(device) = larafin_accounts::device(input.request()).await {
        links.stopped(&device.device_id);
    }
    forget_playing(input.request()).await?;
    log(&user, &item, input.request(), true).await?;
    Ok(NoContent)
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PingQuery {
    pub play_session_id: String,
}

/// `POST /sessions/playing/ping`: keeps the transcoded runs of the play session alive.
pub async fn ping(Query(query): Query<PingQuery>) -> laravel::Result<NoContent> {
    larafin_hls::touch(&query.play_session_id).await?;
    Ok(NoContent)
}
