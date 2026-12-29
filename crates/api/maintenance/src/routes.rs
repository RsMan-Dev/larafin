use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::logs::{index, show};
use crate::restart::{restart, shutdown};

pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/System/Logs", api(index));
        route.get("/System/Logs/Log", api(show));
        route.post("/System/Restart", api(restart));
        route.post("/System/Shutdown", api(shutdown));
    });
}
