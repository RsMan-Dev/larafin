use laravel::http::NoContent;
use laravel::prelude::*;

use larafin_media_answers::media;
use larafin_db::{AdminPolicy, User};
use larafin_images::{forget, store};
use larafin_openapi::UseApi;

use crate::query::ImageQuery;
use crate::serve::serve;

/// `GET /branding/splashscreen`
pub async fn splash_show(Query(query): Query<ImageQuery>) -> laravel::Result<UseApi<Response, media::Image>> {
    let entry = larafin_item_resources::as_image(&laravel::resolve::<larafin_preferences::Preferences>().await?.section("splashscreen").await?).or_abort(404)?;
    serve(&[entry], "Splashscreen", 0, query).await.map(Into::into)
}

/// `POST /branding/splashscreen`
pub async fn splash_store(Authenticated(me): Authenticated<User>, UseApi(body, _): UseApi<laravel::axum::body::Bytes, media::Base64Image>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let entry = store(&body, "Splashscreen", "branding").await?;
    if let Some(old) = larafin_item_resources::as_image(&laravel::resolve::<larafin_preferences::Preferences>().await?.section("splashscreen").await?) {
        forget(&old).await?;
    }
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("splashscreen", &serde_json::to_value(&entry)?).await?;
    Ok(NoContent)
}

/// `DELETE /branding/splashscreen`
pub async fn splash_destroy(Authenticated(me): Authenticated<User>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    if let Some(old) = larafin_item_resources::as_image(&laravel::resolve::<larafin_preferences::Preferences>().await?.section("splashscreen").await?) {
        forget(&old).await?;
    }
    laravel::resolve::<larafin_preferences::Preferences>().await?.save("splashscreen", &serde_json::Value::Object(Default::default())).await?;
    Ok(NoContent)
}
