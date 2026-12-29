use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{add_user, capabilities, full_capabilities, general, message, named, now_viewing, play, playstate, remove_user, viewing};

pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.post("/Sessions/Capabilities", api(capabilities));
        route.post("/Sessions/Capabilities/Full", api(full_capabilities));
        route.post("/Sessions/Viewing", api(now_viewing));
        route.post("/Sessions/{sessionId}/Playing", api(play));
        route.post("/Sessions/{sessionId}/Playing/{command}", api(playstate));
        route.post("/Sessions/{sessionId}/System/{command}", api(named));
        route.post("/Sessions/{sessionId}/Command/{command}", api(named));
        route.post("/Sessions/{sessionId}/Command", api(general));
        route.post("/Sessions/{sessionId}/Message", api(message));
        route.post("/Sessions/{sessionId}/Viewing", api(viewing));
        route.post("/Sessions/{sessionId}/User/{userId}", api(add_user));
        route.delete("/Sessions/{sessionId}/User/{userId}", api(remove_user));
    });
}
