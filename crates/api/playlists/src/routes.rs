use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::items::{add, entries, expand, move_item, of_item, remove};
use crate::lists::{show, store, update};
use crate::sharing::{share_with, unshare, user, users};

pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/Items/{itemId}/Playlists", api(of_item));
        route.post("/Playlists", api(store));
        route.post("/Playlists/{playlistId}", api(update));
        route.get("/Playlists/{playlistId}", api(show));
        route.post("/Playlists/{playlistId}/Items", api(add));
        route.delete("/Playlists/{playlistId}/Items", api(remove));
        route.get("/Playlists/{playlistId}/Items", api(entries));
        route.post("/Playlists/{playlistId}/Items/{itemId}/Move/{newIndex}", api(move_item));
        route.post("/Playlists/{playlistId}/Items/{entryId}/Expand", api(expand));
        route.get("/Playlists/{playlistId}/Users", api(users));
        route.get("/Playlists/{playlistId}/Users/{userId}", api(user));
        route.post("/Playlists/{playlistId}/Users/{userId}", api(share_with));
        route.delete("/Playlists/{playlistId}/Users/{userId}", api(unshare));
    });
}
