use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;

use crate::call::call;
use crate::dashboard::{index, run_task, settings, update};
use crate::file::file;
use crate::youtube::{youtube, youtube_search, youtube_track, youtube_trailer};

pub(crate) fn routes(route: &mut Router) {
    route.get("/extensions/{id}/{stamp}/{file}", file);
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/extensions", index);
        route.post("/extensions/{id}", update);
        route.get("/extensions/{id}/settings", settings);
        route.any("/extensions/{id}/api/{*path}", call);
        route.get("/extensions/{id}/youtube/{key}", youtube);
        route.get("/extensions/{id}/youtube/{key}/{track}", youtube_track);
        route.get("/extensions/{id}/youtube/search/{item}", youtube_search);
        route.get("/extensions/{id}/youtube/trailer/{item}", youtube_trailer);
        route.post("/extensions/{id}/tasks/{name}", run_task);
    });
}
