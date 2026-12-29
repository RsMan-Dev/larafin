//! The DLNA routes: the description and the services a device reads, their actions and subscriptions, and the files it plays.

use laravel::http::middleware::Timeout;
use laravel::prelude::*;

use crate::control::{control, events, service};
use crate::description::description;
use crate::media::{file, stream, subtitles};

pub(crate) fn routes(route: &mut Router) {
    route.get("/dlna/description.xml", description);
    route.get("/dlna/{service}/service.xml", service);
    route.post("/dlna/{service}/control", control);
    route.post("/dlna/{service}/events", events);
    route.get("/dlna/file/{id}", file);
    route.get("/dlna/stream/{id}", stream);
    // A track inside a large film is read out of it first.
    route.get("/dlna/subtitles/{id}/{index}", subtitles).middleware(Timeout::after(10.minutes()));
}
