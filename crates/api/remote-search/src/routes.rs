use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{apply, search};

pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.post("/Items/RemoteSearch/Apply/{itemId}", api(apply));
        route.post("/Items/RemoteSearch/{kind}", api(search));
    });
}
