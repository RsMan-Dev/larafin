use laravel::http::NoContent;
use laravel::prelude::*;

use larafin_db::{Event, Item, Playback, User, UserItem};
use larafin_ids::parse_id;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Playing {
    position_ticks: Option<i64>,
    audio_stream_index: Option<i32>,
    subtitle_stream_index: Option<i32>,
    media_source_id: Option<String>,
    play_method: Option<String>,
    play_session_id: Option<String>,
    live_stream_id: Option<String>,
    #[serde(default)]
    can_seek: bool,
    #[serde(default)]
    is_paused: bool,
    #[serde(default)]
    is_muted: bool,
    volume_level: Option<i32>,
}

impl Playing {
    async fn state(self) -> laravel::Result<larafin_sessions::PlayState> {
        let mut state = larafin_sessions::PlayState { position_ticks: self.position_ticks, audio_stream_index: self.audio_stream_index, subtitle_stream_index: self.subtitle_stream_index,
            media_source_id: self.media_source_id, play_method: self.play_method, is_paused: self.is_paused, is_muted: self.is_muted,
            volume_level: self.volume_level, can_seek: self.can_seek, ..Default::default() };
        larafin_playback::valid_method(&mut state, self.play_session_id.as_deref()).await?;
        Ok(state)
    }
}

pub(crate) async fn record(user: &User, id: &str, query: &Playing, event: Event) -> laravel::Result<Item> {
    let item = Item::find(parse_id(id).or_abort(404)?).await?.or_abort(404)?;
    larafin_item_query::may_see(user, &item).await?.then_some(()).or_abort(404)?;
    let position_ms = query.position_ticks.map(larafin_item_resources::ms);
    UserItem::record(user.id, &item, Playback { position_ms, audio_stream_index: query.audio_stream_index, subtitle_stream_index: query.subtitle_stream_index, event, resume: larafin_playback::resume().await? }).await?;
    Ok(item)
}

/// `POST /playing_items/{id}`: the old protocol, with the report in the query string.
pub async fn playing_start(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<Playing>, request: Request) -> laravel::Result<NoContent> {
    let item = record(&user, &id, &query, Event::Start).await?;
    larafin_playback::playing(&request, &item, query.state().await?).await?;
    larafin_playback::log(&user, &item, &request, false).await?;
    Ok(NoContent)
}

/// `POST /playing_items/{id}/progress`
pub async fn playing_progress(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<Playing>, request: Request) -> laravel::Result<NoContent> {
    let item = record(&user, &id, &query, Event::Progress).await?;
    larafin_playback::playing(&request, &item, query.state().await?).await?;
    Ok(NoContent)
}

/// `DELETE /playing_items/{id}`
pub async fn playing_stopped(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<Playing>, request: Request) -> laravel::Result<NoContent> {
    let item = record(&user, &id, &query, Event::Stop).await?;
    if let Some(session) = query.play_session_id.clone() {
        larafin_hls::stop(&larafin_hls::Owner { device: None, session: Some(session) }).await?;
    }
    if let Some(id) = query.live_stream_id.as_deref().and_then(larafin_ids::parse_id) {
        larafin_live_tv::hls::stop(id).await?;
    }
    larafin_playback::forget_playing(&request).await?;
    larafin_playback::log(&user, &item, &request, true).await?;
    Ok(NoContent)
}
