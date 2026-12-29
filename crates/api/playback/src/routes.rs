use laravel::auth::Authenticate;
use laravel::http::middleware::Timeout;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::{api, api_of};

use crate::{legacy_playlist, legacy_segment, live, ping, progress, start, stop_encoding, stopped, stream, stream_as, subtitles, subtitles_from};

pub(crate) fn routes(route: &mut Router) {
    // Unauthenticated, as Jellyfin's: a legacy segment is named by a playlist id that only this server issued.
    route.get("/Videos/{itemId}/hls/{playlistId}/{segment}", api(legacy_segment));
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/Videos/{itemId}/stream", api(stream));
        route.get("/Videos/{itemId}/stream.{container}", api(stream_as));
        route.get("/Videos/{itemId}/{mediaSourceId}/Subtitles/{index}/{file}", api(subtitles)).middleware(Timeout::after(10.minutes()));
        route.get("/Videos/{itemId}/{mediaSourceId}/Subtitles/{index}/{startPositionTicks}/{file}", api(subtitles_from)).middleware(Timeout::after(10.minutes()));
        route.get("/Audio/{itemId}/master.m3u8", api_of("Playback", larafin_playback::playlist));
        route.get("/Audio/{itemId}/main.m3u8", api_of("Playback", larafin_playback::playlist));
        route.get("/Videos/{itemId}/master.m3u8", api_of("Playback", larafin_live_playback::playlist));
        route.get("/Videos/{itemId}/main.m3u8", api_of("Playback", larafin_live_playback::playlist));
        route.get("/Videos/{itemId}/hls1/{playlistId}/{segment}", api_of("Playback", larafin_live_playback::segment));
        route.get("/Videos/{itemId}/live.m3u8", api(live));
        route.get("/Videos/{itemId}/hls/{playlistId}/stream.m3u8", api(legacy_playlist));
        route.delete("/Videos/ActiveEncodings", api(stop_encoding));
        route.post("/Sessions/Playing", api(start));
        route.post("/Sessions/Playing/Progress", api(progress));
        route.post("/Sessions/Playing/Stopped", api(stopped));
        route.post("/Sessions/Playing/Ping", api(ping));
    });
}
