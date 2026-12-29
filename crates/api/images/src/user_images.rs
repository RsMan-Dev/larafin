use laravel::http::NoContent;
use laravel::prelude::*;

use larafin_media_answers::media;
use larafin_db::{AdminPolicy, Image, LazyJson, User};
use larafin_images::{forget, store};
use larafin_openapi::UseApi;

use crate::query::ImageQuery;
use crate::serve::serve;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserImageQuery {
    user_id: Option<String>,
}

/// The user an avatar request is about: the one named, else the caller; another user's needs an admin.
async fn avatar_owner(me: User, user_id: Option<String>) -> laravel::Result<User> {
    me.authorize(AdminPolicy::edit_preferences, ()).await?;
    let Some(id) = user_id.as_deref().and_then(larafin_ids::parse_id).filter(|id| *id != me.id) else { return Ok(me) };
    me.authorize(AdminPolicy::manage, ()).await?;
    User::find(id).await?.or_abort(404)
}

/// `GET /user_image?user_id=`: without `user_id`, the caller's avatar; anonymous and without one, a 400 as Jellyfin.
pub async fn user_show(Query(target): Query<UserImageQuery>, Query(query): Query<ImageQuery>, request: Request) -> laravel::Result<UseApi<Response, media::Image>> {
    let id = match target.user_id.as_deref() {
        Some(id) => larafin_ids::parse_id(id).or_abort(404)?,
        None => larafin_accounts::user_of(&request).await?.or_abort(400)?.id,
    };
    let user = User::find(id).await?.or_abort(404)?;
    serve(&[user.image.as_ref().map(|i| i.value().clone()).or_abort(404)?], "Primary", 0, query).await.map(Into::into)
}

/// `POST /user_image?user_id=`: the body is the picture in base64.
pub async fn user_store(Authenticated(me): Authenticated<User>, Query(target): Query<UserImageQuery>, UseApi(body, _): UseApi<laravel::axum::body::Bytes, media::Base64Image>) -> laravel::Result<NoContent> {
    let mut user = avatar_owner(me, target.user_id).await?;
    let entry = store(&body, "Primary", &format!("user-{}", user.id.simple())).await?;
    if let Some(old) = user.image.as_ref() {
        forget(old.value()).await?;
    }
    user.update().image(Some(LazyJson::from(entry))).await?;
    larafin_accounts::forget().await?;
    Ok(NoContent)
}

/// `DELETE /user_image?user_id=`
pub async fn user_destroy(Authenticated(me): Authenticated<User>, Query(target): Query<UserImageQuery>) -> laravel::Result<NoContent> {
    let mut user = avatar_owner(me, target.user_id).await?;
    if let Some(old) = user.image.as_ref() {
        forget(old.value()).await?;
    }
    user.update().image(None::<LazyJson<Image>>).await?;
    larafin_accounts::forget().await?;
    Ok(NoContent)
}
