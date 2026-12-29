use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{artist, genre, item, item_sized, music_genre, person, splash_destroy, splash_show, splash_store, studio, user_destroy, user_show, user_store};

pub(crate) fn routes(route: &mut Router) {
    route.get("/Items/{itemId}/Images/{imageType}/{imageIndex?}", api(item));
    route.get("/Persons/{name}/Images/{imageType}/{imageIndex?}", api(person));
    route.get("/Artists/{name}/Images/{imageType}/{imageIndex}", api(artist));
    route.get("/MusicGenres/{name}/Images/{imageType}/{imageIndex?}", api(music_genre));
    route.get("/Items/{itemId}/Images/{imageType}/{imageIndex}/{tag}/{format}/{maxWidth}/{maxHeight}/{percentPlayed}/{unplayedCount}", api(item_sized));
    route.get("/Genres/{name}/Images/{imageType}/{imageIndex?}", api(genre));
    route.get("/Studios/{name}/Images/{imageType}/{imageIndex?}", api(studio));
    route.get("/UserImage", api(user_show));
    route.get("/Branding/Splashscreen", api(splash_show));
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.post("/UserImage", api(user_store));
        route.delete("/UserImage", api(user_destroy));
        route.post("/Branding/Splashscreen", api(splash_store));
        route.delete("/Branding/Splashscreen", api(splash_destroy));
    });
}
