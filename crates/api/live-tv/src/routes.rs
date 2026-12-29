use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{
    channel, channel_mapping_options, channels, close_stream, countries, default_listing_provider, destroy_listing_provider, destroy_tuner_host, discover, guide_info, info, lineups, map_channel, not_a_channel, open_stream,
    playback_info, program, programs, recommended, reset_tuner, search_programs, store_listing_provider, store_tuner_host, stream_file, stream_info, tuner_types,
};

/// The Jellyfin routes of Live TV, behind the device-token sign-in like the rest of the API.
pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/LiveTv/LiveStreamFiles/{streamId}/{file}", api(stream_file));
        route.get("/Channels/{channelId}/Features", api(not_a_channel));
        route.get("/Channels/{channelId}/Items", api(not_a_channel));
        route.get("/Items/{itemId}/PlaybackInfo", api(playback_info));
        route.post("/Items/{itemId}/PlaybackInfo", api(playback_info));
        route.post("/LiveStreams/Open", api(open_stream));
        route.post("/LiveStreams/Close", api(close_stream));
        route.get("/LiveStreams/MediaInfo", api(stream_info));
        route.post("/LiveTv/TunerHosts", api(store_tuner_host));
        route.delete("/LiveTv/TunerHosts", api(destroy_tuner_host));
        route.get("/LiveTv/TunerHosts/Types", api(tuner_types));
        route.get("/LiveTv/Tuners/Discover", api(discover));
        route.get("/LiveTv/Tuners/Discvover", api(discover));
        route.post("/LiveTv/Tuners/{tunerId}/Reset", api(reset_tuner));
        route.post("/LiveTv/ListingProviders", api(store_listing_provider));
        route.delete("/LiveTv/ListingProviders", api(destroy_listing_provider));
        route.get("/LiveTv/ListingProviders/Default", api(default_listing_provider));
        route.get("/LiveTv/ListingProviders/Lineups", api(lineups));
        route.get("/LiveTv/ListingProviders/SchedulesDirect/Countries", api(countries));
        route.get("/LiveTv/ChannelMappingOptions", api(channel_mapping_options));
        route.post("/LiveTv/ChannelMappings", api(map_channel));
        route.get("/LiveTv/Info", api(info));
        route.get("/LiveTv/GuideInfo", api(guide_info));
        route.get("/LiveTv/Channels", api(channels));
        route.get("/LiveTv/Channels/{channelId}", api(channel));
        route.get("/LiveTv/Programs", api(programs));
        route.post("/LiveTv/Programs", api(search_programs));
        // The fixed `Recommended` is registered before `{programId}`, as in the server's routes, so it is not read as an id.
        route.get("/LiveTv/Programs/Recommended", api(recommended));
        route.get("/LiveTv/Programs/{programId}", api(program));
    });
}
