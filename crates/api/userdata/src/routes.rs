use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{favorite, favorite_for_user, played, played_for_user, rate, rate_for_user, show_data, show_data_for_user, unfavorite, unfavorite_for_user, unplayed, unplayed_for_user, unrate, unrate_for_user, update_data, update_data_for_user};

pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.post("/UserItems/{itemId}/Rating", api(rate));
        route.delete("/UserItems/{itemId}/Rating", api(unrate));
        route.post("/Users/{userId}/Items/{itemId}/Rating", api(rate_for_user));
        route.delete("/Users/{userId}/Items/{itemId}/Rating", api(unrate_for_user));
        route.post("/UserFavoriteItems/{itemId}", api(favorite));
        route.delete("/UserFavoriteItems/{itemId}", api(unfavorite));
        route.post("/Users/{userId}/FavoriteItems/{itemId}", api(favorite_for_user));
        route.delete("/Users/{userId}/FavoriteItems/{itemId}", api(unfavorite_for_user));
        route.post("/UserPlayedItems/{itemId}", api(played));
        route.delete("/UserPlayedItems/{itemId}", api(unplayed));
        route.post("/Users/{userId}/PlayedItems/{itemId}", api(played_for_user));
        route.delete("/Users/{userId}/PlayedItems/{itemId}", api(unplayed_for_user));
        route.get("/UserItems/{itemId}/UserData", api(show_data));
        route.get("/Users/{userId}/Items/{itemId}/UserData", api(show_data_for_user));
        route.post("/UserItems/{itemId}/UserData", api(update_data));
        route.post("/Users/{userId}/Items/{itemId}/UserData", api(update_data_for_user));
    });
}
