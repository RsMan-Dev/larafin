use laravel::http::NoContent;
use laravel::prelude::*;

use larafin_db::User;
use larafin_ids::csv_ids;
use larafin_sessions::Play;

use crate::commands::{PLAY_COMMANDS, PLAYSTATE_COMMANDS, Playstate, command, known};

fn ids(list: &str) -> Vec<String> {
    csv_ids(list).into_iter().map(|id| id.simple().to_string()).collect()
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlayQuery {
    play_command: String,
    item_ids: String,
    start_position_ticks: Option<i64>,
    media_source_id: Option<String>,
    audio_stream_index: Option<i32>,
    subtitle_stream_index: Option<i32>,
    start_index: Option<i32>,
}

/// `POST /sessions/{id}/playing`
pub async fn play(Authenticated(me): Authenticated<User>, Params(session): Params<String>, Query(q): Query<PlayQuery>) -> laravel::Result<NoContent> {
    known(&PLAY_COMMANDS, &q.play_command)?;
    let args = Play { play_command: q.play_command, item_ids: ids(&q.item_ids), start_position_ticks: q.start_position_ticks,
        media_source_id: q.media_source_id, audio_stream_index: q.audio_stream_index, subtitle_stream_index: q.subtitle_stream_index, start_index: q.start_index };
    command(&me, &session, "Play", args).await
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SeekQuery {
    seek_position_ticks: Option<i64>,
}

/// `POST /sessions/{id}/playing/{command}`: pause, unpause, stop, seek, next track…
pub async fn playstate(Authenticated(me): Authenticated<User>, Params((session, name)): Params<(String, String)>, Query(q): Query<SeekQuery>) -> laravel::Result<NoContent> {
    known(&PLAYSTATE_COMMANDS, &name)?;
    command(&me, &session, "Playstate", Playstate { command: name, seek_position_ticks: q.seek_position_ticks }).await
}
