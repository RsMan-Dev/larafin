use laravel::http::NoContent;
use laravel::prelude::*;

use larafin_db::{AdminPolicy, User};
use larafin_metadata::download_into;

use crate::lookup::by_id;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    r#type: String,
    image_url: String,
}

/// `POST /items/{id}/remote_images/download?type=&imageUrl=`
pub async fn download(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(q): Query<Download>) -> laravel::Result<NoContent> {
    user.authorize(AdminPolicy::manage, ()).await?;
    let mut item = by_id(&id).await?;
    if !["Primary", "Backdrop", "Logo", "Thumb", "Banner", "Art", "Disc"].contains(&q.r#type.as_str()) {
        return Err(laravel::abort(400));
    }
    download_into(&mut item, &q.r#type, &q.image_url).await?;
    Ok(NoContent)
}
