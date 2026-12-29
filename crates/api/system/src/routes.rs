use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::{api, api_of};

use crate::bitrate::bitrate_test;
use crate::branding::{branding, css, web_manifest};
use crate::display::update_display_preferences;
use crate::info::{empty_list, endpoint, health, info, ping, public_info};
use crate::library::{media_updated, movies_updated, refresh_libraries, series_updated};

pub(crate) fn routes(route: &mut Router) {
    route.get("/System/Info/Public", api(public_info));
    route.get("/health", api(health));
    route.get("/System/Ping", api(ping));
    route.post("/System/Ping", api(ping));
    route.get("/Branding/Configuration", api(branding));
    route.get("/Branding/Css", api(css));
    route.get("/Branding/Css.css", api(css));
    route.get("/web/manifest.json", api(web_manifest));
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/System/Info", api(info));
        route.get("/System/Endpoint", api(endpoint));
        route.post("/Library/Refresh", api(refresh_libraries));
        route.post("/Library/Series/Added", api(series_updated));
        route.post("/Library/Series/Updated", api(series_updated));
        route.post("/Library/Movies/Added", api(movies_updated));
        route.post("/Library/Movies/Updated", api(movies_updated));
        route.post("/Library/Media/Updated", api(media_updated));
        route.get("/Plugins", api(empty_list));
        route.get("/Packages", api(empty_list));
        route.get("/Repositories", api(empty_list));
        route.get("/web/ConfigurationPages", api(empty_list));
        route.get("/Playback/BitrateTest", api(bitrate_test));
        route.get("/DisplayPreferences/{displayPreferencesId}", api_of("System", larafin_server_info::show_display_preferences));
        route.post("/DisplayPreferences/{displayPreferencesId}", api(update_display_preferences));
    });
}
