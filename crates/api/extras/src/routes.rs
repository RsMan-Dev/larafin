use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{ancestors, client_log, download, file, filters2, grouping_options, local_trailers, local_trailers_for_user, playing_progress, playing_start, playing_stopped, root, special_features, special_features_for_user, suggestions, theme_songs, theme_videos, utc_time};

pub(crate) fn routes(route: &mut Router) {
    route.get("/GetUtcTime", api(utc_time));
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/Items/{itemId}/SpecialFeatures", api(special_features));
        route.get("/Users/{userId}/Items/{itemId}/SpecialFeatures", api(special_features_for_user));
        route.get("/Items/{itemId}/LocalTrailers", api(local_trailers));
        route.get("/Users/{userId}/Items/{itemId}/LocalTrailers", api(local_trailers_for_user));
        route.get("/Items/{itemId}/ThemeSongs", api(theme_songs));
        route.get("/Items/{itemId}/ThemeVideos", api(theme_videos));
        route.get("/Items/{itemId}/Ancestors", api(ancestors));
        route.get("/Items/{itemId}/Download", api(download));
        route.get("/Items/{itemId}/File", api(file));
        route.get("/Items/Root", api(root));
        route.get("/Users/{userId}/Items/Root", api(root));
        route.get("/Items/Suggestions", api(suggestions));
        route.get("/Items/Filters2", api(filters2));
        route.get("/UserViews/GroupingOptions", api(grouping_options));
        route.get("/Users/{userId}/GroupingOptions", api(grouping_options));
        route.post("/ClientLog/Document", api(client_log));
        route.post("/PlayingItems/{itemId}", api(playing_start));
        route.post("/PlayingItems/{itemId}/Progress", api(playing_progress));
        route.delete("/PlayingItems/{itemId}", api(playing_stopped));
    });
}
