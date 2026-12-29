use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{
    cancel_series_timer, cancel_timer, destroy_recording, folders, group, groups, recording, recordings, series_timer, series_timers, store_series_timer, store_timer, stream, timer, timer_defaults, timers, update_series_timer, update_timer,
};

/// The Jellyfin routes of the live TV timers and recordings, behind the device-token sign-in like the rest of the API.
pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/LiveTv/LiveRecordings/{recordingId}/stream", api(stream));
        route.get("/LiveTv/Timers", api(timers));
        route.post("/LiveTv/Timers", api(store_timer));
        route.get("/LiveTv/Timers/Defaults", api(timer_defaults));
        route.get("/LiveTv/Timers/{timerId}", api(timer));
        route.post("/LiveTv/Timers/{timerId}", api(update_timer));
        route.delete("/LiveTv/Timers/{timerId}", api(cancel_timer));
        route.get("/LiveTv/SeriesTimers", api(series_timers));
        route.post("/LiveTv/SeriesTimers", api(store_series_timer));
        route.get("/LiveTv/SeriesTimers/{timerId}", api(series_timer));
        route.post("/LiveTv/SeriesTimers/{timerId}", api(update_series_timer));
        route.delete("/LiveTv/SeriesTimers/{timerId}", api(cancel_series_timer));
        route.get("/LiveTv/Recordings", api(recordings));
        route.get("/LiveTv/Recordings/Folders", api(folders));
        route.get("/LiveTv/Recordings/Groups", api(groups));
        route.get("/LiveTv/Recordings/Series", api(groups));
        route.get("/LiveTv/Recordings/Groups/{groupId}", api(group));
        route.get("/LiveTv/Recordings/{recordingId}", api(recording));
        route.delete("/LiveTv/Recordings/{recordingId}", api(destroy_recording));
    });
}
