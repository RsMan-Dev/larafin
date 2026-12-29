use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::{api, api_of};

use crate::{album_artists, artists, counts, empty_list, empty_page, filters, genres, intros, intros_for_user, music_genre, music_genres, person, persons, studio, studios, theme_media};

pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/Items/Counts", api(counts));
        route.get("/Channels", api(empty_page));
        route.get("/Channels/Features", api(empty_list));
        route.get("/Channels/Items/Latest", api(empty_page));
        route.get("/Genres", api(genres));
        route.get("/Genres/{genreName}", api_of("Browse", larafin_names::genre));
        route.get("/MusicGenres", api(music_genres));
        route.get("/MusicGenres/{genreName}", api(music_genre));
        route.get("/Artists", api(artists));
        route.get("/Artists/AlbumArtists", api(album_artists));
        route.get("/Artists/{name}", api_of("Browse", larafin_names::artist));
        route.get("/Years", api_of("Browse", larafin_names::years));
        route.get("/Years/{year}", api_of("Browse", larafin_names::year));
        route.get("/Items/{itemId}/Similar", api_of("Browse", larafin_names::similar));
        for prefix in ["/Movies", "/Shows", "/Trailers", "/Artists", "/Albums"] {
            route.get(&format!("{prefix}/{{itemId}}/Similar"), api_of("Browse", larafin_names::similar));
        }
        route.get("/Persons", api(persons));
        route.get("/Persons/{name}", api(person));
        route.get("/Studios", api(studios));
        route.get("/Studios/{name}", api(studio));
        route.get("/Search/Hints", api(crate::hints::hints));
        route.get("/Items/Filters", api(filters));
        route.get("/Items/{itemId}/Intros", api(intros));
        route.get("/Users/{userId}/Items/{itemId}/Intros", api(intros_for_user));
        route.get("/Items/{itemId}/ThemeMedia", api(theme_media));
    });
}
