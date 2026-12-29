use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{playlist, tile};

/// The Jellyfin trickplay routes, behind the device-token sign-in like the rest of the API.
/// The playlist is registered before the tile route, whose `{file}` also matches `tiles.m3u8`.
pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/Videos/{itemId}/Trickplay/{width}/tiles.m3u8", api(playlist));
        route.get("/Videos/{itemId}/Trickplay/{width}/{file}", api(tile));
    });
}
