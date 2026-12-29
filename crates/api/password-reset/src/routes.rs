use laravel::http::middleware::Throttle;
use laravel::prelude::*;

use larafin_openapi::api;

use crate::{redeem, start};

pub(crate) fn routes(route: &mut Router) {
    route.post("/Users/ForgotPassword", api(start)).middleware(Throttle::per_minute(10).bucket("password-reset"));
    route.post("/Users/ForgotPassword/Pin", api(redeem)).middleware(Throttle::per_minute(10).bucket("password-reset"));
}
