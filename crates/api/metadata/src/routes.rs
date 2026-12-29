use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{client_configuration, download, external_ids, images, providers};

pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/Items/{itemId}/RemoteImages/Providers", api(providers));
        route.get("/Items/{itemId}/RemoteImages", api(images));
        route.post("/Items/{itemId}/RemoteImages/Download", api(download));
        route.get("/Items/{itemId}/ExternalIdInfos", api(external_ids));
        route.get("/Tmdb/ClientConfiguration", api(client_configuration));
    });
}
