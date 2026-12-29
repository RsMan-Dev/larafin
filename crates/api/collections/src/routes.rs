use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::members::{add, of_item, remove};
use crate::sets::store;

pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/Items/{itemId}/Collections", api(of_item));
        route.post("/Collections", api(store));
        route.post("/Collections/{collectionId}/Items", api(add));
        route.delete("/Collections/{collectionId}/Items", api(remove));
    });
}
