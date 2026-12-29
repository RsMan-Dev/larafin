//! The playback of Live TV: an item answers from the library, a channel from its live stream.

use laravel::container::Inject;
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde::Serialize;

use larafin_accounts::UserChoice;
use larafin_db::{AdminPolicy, User};
use larafin_json::Json;
use larafin_link::Links;
use larafin_live_tv::find_channel;
use larafin_openapi::UseApi;

use crate::streams::{MediaSource, media_source};

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct LivePlayback {
    media_sources: Vec<MediaSource>,
    play_session_id: String,
}

/// `GET|POST /items/{id}/playback_info`: a channel answers with its stream; anything else goes to `playback::info`.
pub async fn playback_info(Authenticated(me): Authenticated<User>, Query(who): Query<UserChoice>, Params(id): Params<String>, Query(choice): Query<larafin_playback::StreamChoice>, links: Inject<Links>, input: ValidRequest<larafin_playback::PlaybackInfoBody>) -> laravel::Result<UseApi<Response, Json<larafin_playback::PlaybackInfo>>> {
    let user = Authenticated(who.user(me).await?);
    // An item answers without asking the channels: an id is only one of them.
    let item = match larafin_ids::parse_id(&id) { Some(id) => larafin_item_query::find_visible(id, &user).await?, None => None };
    let channel = if item.is_some() { None } else { find_channel(&id).await? };
    let Some(channel) = channel else {
        return Ok(larafin_playback::info_for(&links, item, user.0, choice, input).await?.into_response().into());
    };
    user.authorize(AdminPolicy::live_tv_access, ()).await?;
    let token = larafin_accounts::token(input.request(), laravel::resolve::<larafin_preferences::Preferences>().await?.legacy_authorization().await?).unwrap_or_default();
    Ok(Json(LivePlayback { media_sources: vec![media_source(&channel, &token)], play_session_id: laravel::str::random(32) }).into_response().into())
}
