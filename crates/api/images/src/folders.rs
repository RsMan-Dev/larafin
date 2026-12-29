use laravel::prelude::*;

use larafin_media_answers::media;
use larafin_openapi::UseApi;

use crate::query::ImageQuery;
use crate::search::named;

/// `GET /genres/{name}/images/{type}/{index?}`: the genre's images under `metadata/Genre`.
pub async fn genre(Params((name, kind, index)): Params<(String, String, Option<usize>)>, Query(query): Query<ImageQuery>) -> laravel::Result<UseApi<Response, media::Image>> {
    let index = index.or(query.image_index).unwrap_or(0);
    named("Genre", &name, &kind, index, query).await.map(Into::into)
}

/// `GET /studios/{name}/images/{type}/{index?}`: the studio's images under `metadata/Studio`.
pub async fn studio(Params((name, kind, index)): Params<(String, String, Option<usize>)>, Query(query): Query<ImageQuery>) -> laravel::Result<UseApi<Response, media::Image>> {
    let index = index.or(query.image_index).unwrap_or(0);
    named("Studio", &name, &kind, index, query).await.map(Into::into)
}

/// `GET /musicgenres/{name}/images/{type}/{index?}`: the music genre's images under `metadata/MusicGenre`.
pub async fn music_genre(Params((name, kind, index)): Params<(String, String, Option<usize>)>, Query(query): Query<ImageQuery>) -> laravel::Result<UseApi<Response, media::Image>> {
    let index = index.or(query.image_index).unwrap_or(0);
    named("MusicGenre", &name, &kind, index, query).await.map(Into::into)
}
