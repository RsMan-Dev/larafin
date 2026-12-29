use laravel::http::NoContent;
use laravel::prelude::*;
use serde::Serialize;

use larafin_db::User;
use larafin_sessions::Sent;
use larafin_sockets::Sockets;

use crate::target::target;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct General<T: Serialize> {
    pub name: String,
    pub arguments: T,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Playstate {
    pub command: String,
    pub seek_position_ticks: Option<i64>,
}

pub(crate) const PLAY_COMMANDS: [&str; 5] = ["PlayNow", "PlayNext", "PlayLast", "PlayInstantMix", "PlayShuffle"];

pub(crate) const PLAYSTATE_COMMANDS: [&str; 9] = ["Stop", "Pause", "Unpause", "NextTrack", "PreviousTrack", "Seek", "Rewind", "FastForward", "PlayPause"];

pub(crate) const GENERAL_COMMANDS: [&str; 43] = ["MoveUp", "MoveDown", "MoveLeft", "MoveRight", "PageUp", "PageDown", "PreviousLetter", "NextLetter", "ToggleOsd", "ToggleContextMenu",
    "Select", "Back", "TakeScreenshot", "SendKey", "SendString", "GoHome", "GoToSettings", "VolumeUp", "VolumeDown", "Mute", "Unmute", "ToggleMute", "SetVolume",
    "SetAudioStreamIndex", "SetSubtitleStreamIndex", "ToggleFullscreen", "DisplayContent", "GoToSearch", "DisplayMessage", "SetRepeatMode", "ChannelUp", "ChannelDown",
    "Guide", "ToggleStats", "PlayMediaSource", "PlayTrailers", "SetShuffleQueue", "PlayState", "PlayNext", "ToggleOsdMenu", "Play", "SetMaxStreamingBitrate", "SetPlaybackOrder"];

/// The name is one of Jellyfin's enum values, else 400 (the route or body does not bind).
pub(crate) fn known(list: &[&str], name: &str) -> laravel::Result<()> {
    list.contains(&name).then_some(()).or_abort(400)
}

pub(crate) async fn command(me: &User, session: &str, kind: &str, args: impl Serialize) -> laravel::Result<NoContent> {
    let sockets = laravel::resolve::<Sockets>().await?;
    let session = target(me, session).await?;
    sockets.send(session, kind, Sent { args, controlling_user_id: me.id.simple().to_string() });
    Ok(NoContent)
}
