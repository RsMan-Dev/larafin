use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::{api, api_of};

use crate::{destroy, destroy_many, index, latest, resume, show_for_user, trailers, views};

pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/Library/MediaFolders", api(views));
        route.get("/Items", api(index));
        route.get("/Users/{userId}/Items", api(index));
        route.get("/Items/{itemId}", api_of("Items", larafin_item_detail::show));
        route.delete("/Items", api(destroy_many));
        route.delete("/Items/{itemId}", api(destroy));
        route.get("/UserViews", api_of("Items", larafin_item_query::user_views));
        route.get("/Users/{userId}/Views", api_of("Items", larafin_item_query::user_views));
        route.get("/Items/Latest", api(latest));
        route.get("/Users/{userId}/Items/Latest", api(latest));
        route.get("/Trailers", api(trailers));
        route.get("/Users/{userId}/Items/{itemId}", api(show_for_user));
        route.get("/UserItems/Resume", api(resume));
        route.get("/Users/{userId}/Items/Resume", api(resume));
    });
}
