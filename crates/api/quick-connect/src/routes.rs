use laravel::auth::Authenticate;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{authenticate, authorize, connect, enabled, initiate, socket};

pub(crate) fn routes(route: &mut Router) {
    route.post("/Users/AuthenticateWithQuickConnect", api(authenticate)).middleware(Throttle::per_minute(10).bucket("sign-in"));
    route.get("/QuickConnect/Enabled", api(enabled));
    route.post("/QuickConnect/Initiate", api(initiate)).middleware(Throttle::per_minute(10).bucket("quick-connect"));
    route.get("/QuickConnect/Connect", api(connect));
    route.get("/QuickConnect/Socket", socket);
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.post("/QuickConnect/Authorize", api(authorize)).middleware(Throttle::per_minute(10).bucket("quick-connect"));
    });
}
