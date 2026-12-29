use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::activity::activity;
use crate::auth::{api_key_destroy, api_key_store, api_keys, auth_providers, reset_providers};
use crate::config::{branding, encoding, live_tv, metadata, metadata_options, network, show, show_named, update, update_branding, update_encoding, update_live_tv, update_metadata, update_named, update_network, update_web_theme, update_xbmc_metadata, web_theme_section, xbmc_metadata};
use crate::devices::{device_destroy, device_index, device_info, device_options, device_options_update};
use crate::sessions::sessions;
use crate::storage::{physical_paths, storage_info};

pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/System/Configuration", api(show));
        route.post("/System/Configuration", api(update));
        route.get("/System/Configuration/encoding", api(encoding));
        route.post("/System/Configuration/encoding", api(update_encoding));
        route.get("/System/Configuration/network", api(network));
        route.post("/System/Configuration/network", api(update_network));
        route.get("/System/Configuration/metadata", api(metadata));
        route.post("/System/Configuration/metadata", api(update_metadata));
        route.get("/System/Configuration/xbmcmetadata", api(xbmc_metadata));
        route.post("/System/Configuration/xbmcmetadata", api(update_xbmc_metadata));
        route.get("/System/Configuration/livetv", api(live_tv));
        route.post("/System/Configuration/livetv", api(update_live_tv));
        route.get("/System/Configuration/Branding", api(branding));
        route.post("/System/Configuration/Branding", api(update_branding));
        route.get("/System/Configuration/webtheme", api(web_theme_section));
        route.post("/System/Configuration/webtheme", api(update_web_theme));
        route.get("/System/Configuration/{key}", api(show_named));
        route.post("/System/Configuration/{key}", api(update_named));
        route.get("/Sessions", api(sessions));
        route.get("/Devices", api(device_index));
        route.delete("/Devices", api(device_destroy));
        route.get("/Devices/Info", api(device_info));
        route.get("/Devices/Options", api(device_options));
        route.post("/Devices/Options", api(device_options_update));
        route.get("/System/Info/Storage", api(storage_info));
        route.get("/System/ActivityLog/Entries", api(activity));
        route.get("/Auth/Providers", api(auth_providers));
        route.get("/Auth/PasswordResetProviders", api(reset_providers));
        route.get("/Auth/Keys", api(api_keys));
        route.post("/Auth/Keys", api(api_key_store));
        route.delete("/Auth/Keys/{key}", api(api_key_destroy));
        route.get("/System/Configuration/MetadataOptions/Default", api(metadata_options));
        route.get("/Library/PhysicalPaths", api(physical_paths));
    });
}
