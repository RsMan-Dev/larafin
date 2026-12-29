use laravel::auth::Authenticate;
use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{authenticate_by_name, configuration, configuration_of, destroy, index, logout, me, password, password_of, policy, public, show, store, update};

pub(crate) fn routes(route: &mut Router) {
    route.get("/Users/Public", api(public));
    route.post("/Users/AuthenticateByName", api(authenticate_by_name)).middleware(Throttle::per_minute(10).bucket("sign-in"));
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/Users/Me", api(me));
        route.post("/Users/Password", api(password));
        route.get("/Users", api(index));
        route.post("/Users", api(update));
        route.post("/Users/New", api(store));
        route.get("/Users/{userId}", api(show));
        route.delete("/Users/{userId}", api(destroy));
        route.post("/Users/{userId}/Policy", api(policy));
        route.post("/Users/{userId}/Password", api(password_of));
        route.post("/Users/Configuration", api(configuration));
        route.post("/Users/{userId}/Configuration", api(configuration_of));
        route.post("/Sessions/Logout", api(logout));
    });
}
