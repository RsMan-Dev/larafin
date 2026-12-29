use laravel::prelude::*;

use larafin_media_answers::media;
use larafin_db::{Item, LazyJson, Person};
use larafin_openapi::UseApi;

use crate::cache::cached;
use crate::query::ImageQuery;
use crate::search::{chapter, library_or_logo};
use crate::serve::serve;

/// `GET /items/{id}/images/{type}/{index?}`: clients load images without a token.
pub async fn item(Params((id, kind, index)): Params<(String, String, Option<usize>)>, Query(query): Query<ImageQuery>, request: Request) -> laravel::Result<UseApi<Response, media::Image>> {
    if let Some(hit) = cached(&query, &request).await? {
        return Ok(hit.into());
    }
    let id = larafin_ids::parse_id(&id).or_abort(404)?;
    let index = index.or(query.image_index).unwrap_or(0);
    if kind == "Chapter" {
        return chapter(id, index).await.map(Into::into);
    }
    // Clients ask for a person's portrait here too, by the person's id.
    let images = match Item::find(id).await? {
        Some(item) => item.images,
        None => match Person::find(id).await? {
            Some(person) => person.images.map(LazyJson::from),
            None => return library_or_logo(id, &kind, query).await.map(Into::into),
        },
    };
    serve(images.as_deref().map_or(&[], Vec::as_slice), &kind, index, query).await.map(Into::into)
}

/// `GET /persons/{name}/images/{type}/{index?}`: the same images, from `people.images`.
pub async fn person(Params((name, kind, index)): Params<(String, String, Option<usize>)>, Query(query): Query<ImageQuery>, request: Request) -> laravel::Result<UseApi<Response, media::Image>> {
    if let Some(hit) = cached(&query, &request).await? {
        return Ok(hit.into());
    }
    let person = Person::first_where(Person::name.eq(&name)).await?.or_abort(404)?;
    serve(person.images.as_deref().map_or(&[], Vec::as_slice), &kind, index.or(query.image_index).unwrap_or(0), query).await.map(Into::into)
}

/// `GET /artists/{name}/images/{type}/{index}`: the image of the music artist item.
pub async fn artist(Params((name, kind, index)): Params<(String, String, usize)>, Query(query): Query<ImageQuery>, request: Request) -> laravel::Result<UseApi<Response, media::Image>> {
    if let Some(hit) = cached(&query, &request).await? {
        return Ok(hit.into());
    }
    let item = Item::first_where(Item::kind.eq("MusicArtist") & Item::name.eq(&name)).await?.or_abort(404)?;
    serve(item.images.as_deref().map_or(&[], Vec::as_slice), &kind, index, query).await.map(Into::into)
}

pub(crate) type SizedPath = (String, String, usize, String, String, u32, u32, String, String);

/// `GET /items/{id}/images/{type}/{index}/{tag}/{format}/{max_width}/{max_height}/{percent_played}/{unplayed_count}`: the old form, sizes in the path.
pub async fn item_sized(Params((id, kind, index, tag, format, max_width, max_height, percent, unplayed)): Params<SizedPath>, request: Request) -> laravel::Result<UseApi<Response, media::Image>> {
    let query = ImageQuery {
        max_width: Some(max_width), max_height: Some(max_height), fill_width: None, fill_height: None, width: None, height: None, quality: 90, tag: Some(tag),
        format: Some(format), percent_played: percent.parse().ok(), unplayed_count: unplayed.parse().ok(), blur: None, background_color: None, foreground_layer: None, image_index: None,
    };
    item(Params((id, kind, Some(index))), Query(query), request).await
}
