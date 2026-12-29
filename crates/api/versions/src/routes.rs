use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{merge, parts, split};

/// The Jellyfin routes of the versions, behind the device-token sign-in like the rest of the API.
pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.post("/Videos/MergeVersions", api(merge));
        route.delete("/Videos/{itemId}/AlternateSources", api(split));
        route.get("/Videos/{itemId}/AdditionalParts", api(parts));
    });
}
