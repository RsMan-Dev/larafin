use laravel::prelude::*;

use larafin_openapi::api;

use crate::{complete, configuration, done, store_user, update_configuration, user};

pub(crate) fn routes(route: &mut Router) {
    route.get("/Startup/Configuration", api(configuration));
    route.post("/Startup/Configuration", api(update_configuration));
    route.get("/Startup/User", api(user));
    route.get("/Startup/FirstUser", api(user));
    route.post("/Startup/User", api(store_user));
    route.post("/Startup/RemoteAccess", api(done));
    route.post("/Startup/Complete", api(complete));
}
