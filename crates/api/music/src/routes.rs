use laravel::auth::Authenticate;
use laravel::prelude::*;

use larafin_accounts::DeviceTokens;
use larafin_openapi::api;

use crate::{by_id, by_playlist, by_query, destroy, genre, genre_by_query, lyrics, no_provider, remote_lyrics, store};

pub(crate) fn routes(route: &mut Router) {
    route.middleware(Authenticate::via::<DeviceTokens>()).group(|route| {
        route.get("/Items/{itemId}/InstantMix", api(by_id));
        route.get("/Songs/{itemId}/InstantMix", api(by_id));
        route.get("/Albums/{itemId}/InstantMix", api(by_id));
        route.get("/Artists/{itemId}/InstantMix", api(by_id));
        route.get("/Artists/InstantMix", api(by_query));
        route.get("/Playlists/{itemId}/InstantMix", api(by_playlist));
        route.get("/MusicGenres/{name}/InstantMix", api(genre));
        route.get("/MusicGenres/InstantMix", api(genre_by_query));
        route.get("/Audio/{itemId}/Lyrics", api(lyrics));
        route.post("/Audio/{itemId}/Lyrics", api(store));
        route.delete("/Audio/{itemId}/Lyrics", api(destroy));
        route.get("/Audio/{itemId}/RemoteSearch/Lyrics", api(remote_lyrics));
        route.post("/Audio/{itemId}/RemoteSearch/Lyrics/{lyricId}", api(no_provider));
        route.get("/Providers/Lyrics/{lyricId}", api(no_provider));
    });
}
