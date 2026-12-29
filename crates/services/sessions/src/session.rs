//! The sessions `/Sessions` and the dashboard show: each device active since the server booted, with what it shows, plays and can do.

use std::collections::HashMap;

use laravel::str::Uuid;
use serde::Serialize;

use larafin_accounts::BOOTED;
use larafin_db::{AdminPolicy, Device, User};
use larafin_item_resources::{ItemResource, ItemView};
use larafin_settings::server_id;
use larafin_sockets::Sockets;

use crate::remote::{SessionUser, now_viewing_of, session_state};
use crate::report::{Capabilities, PlayState, QueueItem};

pub fn date(t: Option<laravel::time::Timestamp>) -> Option<String> {
    t.map(|t| t.to_string())
}

pub async fn user_names() -> laravel::Result<HashMap<Uuid, String>> {
    Ok(User::query().get().await?.into_iter().map(|u| (u.id, u.name)).collect())
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Session {
    pub id: String,
    pub user_id: String,
    pub user_name: String,
    pub client: String,
    pub device_name: String,
    pub device_id: String,
    pub application_version: String,
    pub last_activity_date: Option<String>,
    pub last_playback_check_in: String,
    pub server_id: String,
    pub is_active: bool,
    pub supports_media_control: bool,
    pub supports_remote_control: bool,
    pub has_custom_device_name: bool,
    pub play_state: PlayState,
    pub capabilities: Capabilities,
    pub now_playing_item: Option<ItemResource>,
    pub now_viewing_item: Option<ItemResource>,
    pub additional_users: Vec<SessionUser>,
    pub now_playing_queue: Vec<QueueItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub playlist_item_id: Option<String>,
    pub playable_media_types: Vec<String>,
    pub supported_commands: Vec<String>,
}

/// The sessions `me` may see: all of them for an admin, else those where `me` is the user or an additional user.
pub async fn session_list(me: &User, active_within_seconds: Option<i64>) -> laravel::Result<(ItemView, Vec<Session>)> {
    let (view, mut list) = all_sessions(me, active_within_seconds).await?;
    if !AdminPolicy::manage(me) {
        let mine = me.id.simple().to_string();
        list.retain(|s| s.user_id == mine || s.additional_users.iter().any(|u| u.user_id == mine));
    }
    Ok((view, list))
}

/// Every session active since the server started (or within the given seconds), whoever the user is.
pub async fn all_sessions(me: &User, active_within_seconds: Option<i64>) -> laravel::Result<(ItemView, Vec<Session>)> {
    let sockets = laravel::resolve::<Sockets>().await?;
    let now = laravel::now().timestamp().as_second();
    let users = user_names().await?;
    let since = laravel::time::Timestamp::from_second(active_within_seconds.map_or(*BOOTED, |s| (now - s).max(*BOOTED)))?;
    let query = Device::query().filter(Device::api_key.is_null() & Device::last_activity_at.ge(since));
    let visible: Vec<(Device, String)> = query.order_by(Device::last_activity_at.desc()).get().await?.into_iter()
        .map(|d| { let name = users.get(&d.user_id).cloned().unwrap_or_default(); (d, name) })
        .collect();
    let ids: Vec<i64> = visible.iter().map(|(d, _)| d.id).collect();
    let (mut shown_ids, added, reported, mut playing) = session_state(&ids).await?;
    shown_ids.extend(playing.iter().map(|p| p.as_ref().map(|p| p.item)));
    // One query renders both the viewed and the played items.
    let (view, mut viewing) = now_viewing_of(&shown_ids, me).await?;
    let now_playing = viewing.split_off(ids.len());
    let states = playing.iter_mut().map(|p| p.take().map(|p| (p.state, p.checked_in, p.queue, p.playlist_item_id)).unwrap_or_else(|| (PlayState::default(), larafin_ids::NEVER.to_owned(), Vec::new(), None)));
    let list = visible.into_iter().zip(viewing).zip(added).zip(reported).zip(now_playing.into_iter().zip(states)).map(|(((((d, user), now_viewing_item), additional_users), capabilities), (now_playing_item, (play_state, last_playback_check_in, now_playing_queue, playlist_item_id)))| Session {
        id: d.id.to_string(), user_id: d.user_id.simple().to_string(), user_name: user, client: d.app_name, device_name: d.device_name,
        device_id: d.device_id, application_version: d.app_version, last_activity_date: date(d.last_activity_at), last_playback_check_in, server_id: server_id().to_owned(),
        // As Jellyfin: controllable when the client says so and its socket can carry the commands.
        is_active: true, supports_media_control: capabilities.supports_media_control && sockets.connected(d.id),
        supports_remote_control: capabilities.supports_media_control && sockets.connected(d.id), has_custom_device_name: false,
        play_state, now_playing_item: now_playing_item.map(ItemResource),
        playable_media_types: capabilities.playable_media_types.clone(), supported_commands: capabilities.supported_commands.clone(),
        capabilities, now_viewing_item: now_viewing_item.map(ItemResource), additional_users, now_playing_queue, playlist_item_id,
    }).collect();
    Ok((view, list))
}
