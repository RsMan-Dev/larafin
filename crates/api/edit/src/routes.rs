use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{content_type, editor, image_destroy, image_index, image_move, image_store, image_store_at, refresh, update};

pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.post("/Items/{itemId}/ContentType", api(content_type));
        route.post("/Items/{itemId}/Refresh", api(refresh));
        route.post("/Items/{itemId}", api(update));
        route.get("/Items/{itemId}/MetadataEditor", api(editor));
        route.get("/Items/{itemId}/Images", api(image_index));
        route.post("/Items/{itemId}/Images/{imageType}", api(image_store));
        route.post("/Items/{itemId}/Images/{imageType}/{imageIndex}", api(image_store_at));
        route.post("/Items/{itemId}/Images/{imageType}/{imageIndex}/Index", api(image_move));
        route.delete("/Items/{itemId}/Images/{imageType}/{imageIndex?}", api(image_destroy));
    });
}
