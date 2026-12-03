use laravel::auth::Authenticate;
use laravel::prelude::*;

use crate::jellyfin::api::{images, items, playback, shows, system, userdata, users};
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
        route.get("/items/{id}/playback_info", playback::info);
        route.post("/items/{id}/playback_info", playback::info);
        route.get("/videos/{id}/stream", playback::stream);
        route.get("/videos/{id}/stream.{container}", playback::stream_as);
        route.post("/sessions/playing", playback::start);
        route.post("/sessions/playing/progress", playback::progress);
        route.post("/sessions/playing/stopped", playback::stopped);
        route.post("/sessions/playing/ping", playback::ping);
        route.get("/users/{user_id}/items/resume", items::resume);
        route.post("/user_favorite_items/{id}", userdata::favorite);
        route.delete("/user_favorite_items/{id}", userdata::unfavorite);
        route.post("/users/{user_id}/favorite_items/{id}", userdata::favorite_for_user);
        route.delete("/users/{user_id}/favorite_items/{id}", userdata::unfavorite_for_user);
        route.post("/user_played_items/{id}", userdata::played);
        route.delete("/user_played_items/{id}", userdata::unplayed);
        route.post("/users/{user_id}/played_items/{id}", userdata::played_for_user);
        route.delete("/users/{user_id}/played_items/{id}", userdata::unplayed_for_user);
        route.get("/user_items/{id}/user_data", userdata::show_data);
        route.get("/users/{user_id}/items/{id}/user_data", userdata::show_data_for_user);
        route.post("/user_items/{id}/user_data", userdata::update_data);
        route.post("/users/{user_id}/items/{id}/user_data", userdata::update_data_for_user);
    });
}
