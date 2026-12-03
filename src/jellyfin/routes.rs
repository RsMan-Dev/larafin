use laravel::prelude::*;

use crate::jellyfin::api::system;

pub fn routes(route: &mut Router) {
    route.get("/system/info/public", system::public_info);
}
