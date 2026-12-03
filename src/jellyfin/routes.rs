use laravel::auth::Authenticate;
use laravel::prelude::*;

use crate::jellyfin::api::{system, users};
use crate::jellyfin::auth::DeviceTokens;

pub fn routes(route: &mut Router) {
    route.get("/system/info/public", system::public_info);
    route.get("/users/public", users::public);
    route.post("/users/authenticate_by_name", users::authenticate_by_name);
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/users/me", users::me);
        route.get("/users/{id}", users::show);
    });
}
