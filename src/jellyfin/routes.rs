use laravel::auth::Authenticate;
use laravel::prelude::*;

use crate::jellyfin::api::{images, items, shows, system, users};
use crate::jellyfin::auth::DeviceTokens;

pub fn routes(route: &mut Router) {
    route.get("/system/info/public", system::public_info);
    route.get("/users/public", users::public);
    route.post("/users/authenticate_by_name", users::authenticate_by_name);
    route.get("/items/{id}/images/{kind}/{index?}", images::item);
    route.get("/persons/{name}/images/{kind}/{index?}", images::person);
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/users/me", users::me);
        route.get("/users/{id}", users::show);
        route.get("/shows/next_up", shows::next_up);
        route.get("/shows/{id}/seasons", shows::seasons);
        route.get("/shows/{id}/episodes", shows::episodes);
        route.get("/user_views", items::views);
        route.get("/users/{user_id}/views", items::views);
        route.get("/items", items::index);
        route.get("/users/{user_id}/items", items::index);
        route.get("/items/latest", items::latest);
        route.get("/users/{user_id}/items/latest", items::latest);
        route.get("/items/{id}", items::show);
        route.get("/users/{user_id}/items/{id}", items::show_for_user);
        route.get("/user_items/resume", items::resume);
        route.get("/users/{user_id}/items/resume", items::resume);
    });
}
