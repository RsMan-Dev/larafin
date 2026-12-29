use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{legacy_segment, segment, stream, stream_as, universal};

pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/Audio/{itemId}/stream", api(stream));
        route.get("/Audio/{itemId}/stream.{container}", api(stream_as));
        route.get("/Audio/{itemId}/hls/{segment}/stream.{container}", api(legacy_segment));
        route.get("/Audio/{itemId}/universal", api(universal));
        route.get("/Audio/{itemId}/hls1/{playlistId}/{segment}", api(segment));
    });
}
