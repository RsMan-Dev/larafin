use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{destroy, download_remote, playlist, remote_file, search_remote, upload};

pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/Items/{itemId}/RemoteSearch/Subtitles/{language}", api(search_remote));
        route.post("/Items/{itemId}/RemoteSearch/Subtitles/{language}", api(download_remote));
        route.get("/Providers/Subtitles/Subtitles/{subtitleId}", api(remote_file));
        route.post("/Videos/{itemId}/Subtitles", api(upload));
        route.delete("/Videos/{itemId}/Subtitles/{index}", api(destroy));
        route.get("/Videos/{itemId}/{mediaSourceId}/Subtitles/{index}/subtitles.m3u8", api(playlist));
    });
}
