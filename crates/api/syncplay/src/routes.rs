use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{buffering, create, ignore_wait, index, join, leave, move_item, next_item, pause, ping, previous_item, queue, ready, remove, repeat_mode, seek, set_new_queue, set_playlist_item, show, shuffle_mode, stop, unpause};

pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/SyncPlay/List", api(index));
        route.post("/SyncPlay/New", api(create));
        route.post("/SyncPlay/Join", api(join));
        route.post("/SyncPlay/Leave", api(leave));
        route.post("/SyncPlay/Pause", api(pause));
        route.post("/SyncPlay/Unpause", api(unpause));
        route.post("/SyncPlay/Stop", api(stop));
        route.post("/SyncPlay/Seek", api(seek));
        route.post("/SyncPlay/Ping", api(ping));
        route.post("/SyncPlay/Buffering", api(buffering));
        route.post("/SyncPlay/Ready", api(ready));
        route.post("/SyncPlay/SetIgnoreWait", api(ignore_wait));
        route.post("/SyncPlay/SetNewQueue", api(set_new_queue));
        route.post("/SyncPlay/SetPlaylistItem", api(set_playlist_item));
        route.post("/SyncPlay/NextItem", api(next_item));
        route.post("/SyncPlay/PreviousItem", api(previous_item));
        route.post("/SyncPlay/RemoveFromPlaylist", api(remove));
        route.post("/SyncPlay/MovePlaylistItem", api(move_item));
        route.post("/SyncPlay/Queue", api(queue));
        route.post("/SyncPlay/SetRepeatMode", api(repeat_mode));
        route.post("/SyncPlay/SetShuffleMode", api(shuffle_mode));
        route.get("/SyncPlay/{id}", api(show));
    });
}
