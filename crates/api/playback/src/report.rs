//! The session reports a client sends while an item plays, and the play state they keep.

use laravel::prelude::*;

use larafin_db::{Event, Item, Playback, User, UserItem};
use larafin_playback::{resume, valid_method};
use larafin_sessions::{PlayState, QueueItem};

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct Report {
    pub(crate) item_id: String,
    pub(crate) position_ticks: Option<i64>,
    #[serde(default)]
    pub(crate) can_seek: bool,
    #[serde(default)]
    pub(crate) is_paused: bool,
    #[serde(default)]
    pub(crate) is_muted: bool,
    pub(crate) volume_level: Option<i32>,
    pub(crate) audio_stream_index: Option<i32>,
    pub(crate) subtitle_stream_index: Option<i32>,
    pub(crate) media_source_id: Option<String>,
    pub(crate) play_method: Option<String>,
    pub(crate) repeat_mode: Option<String>,
    pub(crate) playback_order: Option<String>,
    pub(crate) live_stream_id: Option<String>,
    #[schemars(extend("default" = []))]
    pub(crate) now_playing_queue: Option<Vec<QueueItem>>,
    pub(crate) playlist_item_id: Option<String>,
    pub play_session_id: Option<String>,
    #[serde(default)]
    pub(crate) failed: bool,
}

impl Report {
    /// The `PlayerStateInfo` a session shows, from the report's fields (request input cannot flatten).
    pub(crate) async fn state(&self) -> laravel::Result<PlayState> {
        let default = PlayState::default();
        let mut state = PlayState {
            position_ticks: self.position_ticks,
            can_seek: self.can_seek,
            is_paused: self.is_paused,
            is_muted: self.is_muted,
            volume_level: self.volume_level,
            audio_stream_index: self.audio_stream_index,
            subtitle_stream_index: self.subtitle_stream_index,
            media_source_id: self.media_source_id.clone(),
            play_method: self.play_method.clone(),
            repeat_mode: self.repeat_mode.clone().unwrap_or(default.repeat_mode),
            playback_order: self.playback_order.clone().unwrap_or(default.playback_order),
            live_stream_id: self.live_stream_id.clone(),
        };
        valid_method(&mut state, self.play_session_id.as_deref()).await?;
        Ok(state)
    }
}

/// Stores a report on the user's row for the item.
pub(crate) async fn save(user: &User, report: &Report, event: Event) -> laravel::Result<Item> {
    let item = Item::find(larafin_ids::parse_id(&report.item_id).or_abort(404)?).await?.or_abort(404)?;
    // A hidden item would show its details to the user through `/Sessions`.
    larafin_item_query::may_see(user, &item).await?.then_some(()).or_abort(404)?;
    if matches!(event, Event::Progress | Event::Stop) && report.position_ticks.is_some_and(|t| t < 0) {
        return Err(laravel::abort(400));
    }
    // Jellyfin's OnPlaybackStopped: a failed playback saves nothing.
    if matches!(event, Event::Stop) && report.failed {
        return Ok(item);
    }
    let position_ms = report.position_ticks.map(larafin_item_resources::ms);
    UserItem::record(user.id, &item, Playback { position_ms, audio_stream_index: report.audio_stream_index, subtitle_stream_index: report.subtitle_stream_index, event, resume: resume().await? }).await?;
    Ok(item)
}
