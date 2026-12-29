use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::archive::{create, index, manifest};
use crate::restore::restore;

pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/Backup", api(index));
        route.post("/Backup/Create", api(create));
        route.get("/Backup/Manifest", api(manifest));
        route.post("/Backup/Restore", api(restore));
    });
}
