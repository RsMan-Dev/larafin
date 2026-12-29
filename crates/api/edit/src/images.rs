use laravel::axum::body::Bytes;
use laravel::http::NoContent;
use laravel::prelude::*;
use serde::Serialize;

use larafin_media_answers::media;
use larafin_db::{Image, LazyJson, User};
use larafin_json::Json;
use larafin_metadata::add_image;
use larafin_metadata::edit::images;
use larafin_openapi::UseApi;

use crate::update::editable;

const KINDS: [&str; 7] = ["Primary", "Backdrop", "Banner", "Logo", "Thumb", "Art", "Disc"];

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ImageInfo {
    image_type: String,
    image_index: i32,
    image_tag: String,
    width: Option<i64>,
    height: Option<i64>,
    blur_hash: Option<String>,
    size: u64,
}

/// `GET /items/{id}/images`
pub async fn image_index(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Vec<ImageInfo>>> {
    let item = larafin_item_query::extras::visible(&user, &id).await?;
    let mut seen = std::collections::HashMap::new();
    let list = images(&item);
    let mut infos = Vec::with_capacity(list.len());
    for i in &list {
        let index = seen.entry(i.kind.clone()).or_insert(-1);
        *index += 1;
        // Jellyfin reports the file's length; a missing file counts as 0 rather than failing the list.
        let size = match laravel::storage::disk(&i.disk) {
            Ok(disk) => disk.size(&i.path).await.unwrap_or(0),
            Err(_) => 0,
        };
        infos.push(ImageInfo { image_type: i.kind.clone(), image_index: *index, image_tag: Image::cache_tag(i), width: i.width, height: i.height, blur_hash: i.blurhash.clone(), size });
    }
    Ok(Json(infos))
}

/// `POST /items/{id}/images/{kind}`: the body is the picture in base64, as jellyfin-web sends it.
/// It replaces the image of that kind, except backdrops, which pile up.
pub async fn image_store(Authenticated(user): Authenticated<User>, Params((id, kind)): Params<(String, String)>, UseApi(body, _): UseApi<Bytes, media::Base64Image>) -> laravel::Result<NoContent> {
    if !KINDS.contains(&kind.as_str()) {
        return Err(laravel::abort(400));
    }
    let mut item = editable(&user, &id).await?;
    let entry = larafin_images::store(&body, &kind, &item.id.simple().to_string()).await?;
    add_image(&mut item, entry).await?;
    Ok(NoContent)
}

/// `POST /items/{id}/images/{kind}/{index}`: replaces the `index`th image of that kind, or adds it, as Jellyfin's `SetImage`.
pub async fn image_store_at(Authenticated(user): Authenticated<User>, Params((id, kind, index)): Params<(String, String, usize)>, UseApi(body, _): UseApi<Bytes, media::Base64Image>) -> laravel::Result<NoContent> {
    if !KINDS.contains(&kind.as_str()) {
        return Err(laravel::abort(400));
    }
    let mut item = editable(&user, &id).await?;
    let entry = larafin_images::store(&body, &kind, &item.id.simple().to_string()).await?;
    let mut list = images(&item);
    match list.iter().enumerate().filter(|(_, i)| i.kind == kind.as_str()).nth(index).map(|(at, _)| at) {
        Some(at) => list[at] = entry,
        None => list.push(entry),
    }
    item.update().images(Some(LazyJson::from(list))).await?;
    larafin_metadata::save(item.id).await;
    Ok(NoContent)
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NewIndex {
    new_index: usize,
}

/// `POST /items/{id}/images/{kind}/{index}/index?new_index=`: moves one image among those of its kind.
pub async fn image_move(Authenticated(user): Authenticated<User>, Params((id, kind, index)): Params<(String, String, usize)>, Query(to): Query<NewIndex>) -> laravel::Result<NoContent> {
    let mut item = editable(&user, &id).await?;
    let (mut same, other): (Vec<Image>, Vec<Image>) = images(&item).into_iter().partition(|i| i.kind == kind.as_str());
    (index < same.len() && to.new_index < same.len()).then_some(()).or_abort(400)?;
    let moved = same.remove(index);
    same.insert(to.new_index, moved);
    item.update().images(Some(LazyJson::from(other.into_iter().chain(same).collect::<Vec<_>>()))).await?;
    larafin_metadata::save(item.id).await;
    Ok(NoContent)
}

/// `DELETE /items/{id}/images/{kind}/{index?}`: forgets the image; an uploaded file goes with it.
pub async fn image_destroy(Authenticated(user): Authenticated<User>, Params((id, kind, index)): Params<(String, String, Option<usize>)>) -> laravel::Result<NoContent> {
    let mut item = editable(&user, &id).await?;
    let mut list = images(&item);
    let at = list.iter().enumerate().filter(|(_, i)| i.kind == kind.as_str()).nth(index.unwrap_or(0)).map(|(at, _)| at).or_abort(404)?;
    let removed = list.remove(at);
    larafin_images::forget(&removed).await?;
    item.update().images(Some(LazyJson::from(list))).await?;
    larafin_metadata::remove(item.id, &removed).await;
    larafin_metadata::save(item.id).await;
    Ok(NoContent)
}
