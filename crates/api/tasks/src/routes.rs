use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{index, run, show, stop, triggers};

/// The Jellyfin routes of the scheduled tasks, behind the device-token sign-in like the rest of the API.
pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/ScheduledTasks", api(index));
        route.get("/ScheduledTasks/{taskId}", api(show));
        route.post("/ScheduledTasks/Running/{taskId}", api(run));
        route.delete("/ScheduledTasks/Running/{taskId}", api(stop));
        route.post("/ScheduledTasks/{taskId}/Triggers", api(triggers));
    });
}
