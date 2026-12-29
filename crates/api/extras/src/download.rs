use laravel::prelude::*;

use larafin_db::{Activity, User, policy};
use larafin_item_query::extras::visible;
use larafin_media_answers::media;
use larafin_openapi::UseApi;

/// `GET /items/{id}/download`: the stored file as an attachment, for users allowed to download.
pub async fn download(Authenticated(user): Authenticated<User>, Params(id): Params<String>, request: Request) -> laravel::Result<UseApi<Response, media::Video>> {
    if !policy(&user).enable_content_downloading {
        return Err(laravel::abort(403));
    }
    let item = visible(&user, &id).await?;
    if !item.leaf() {
        return Err(laravel::abort(400));
    }
    let device = larafin_accounts::device(&request).await?;
    let name = larafin_server_text::server("UserDownloadingItemWithValues", &[&user.name, &item.name]).await?;
    let overview = larafin_server_text::server("AppDeviceValues", &[&device.app_name, &device.device_name]).await?;
    Activity::log("UserDownloadingContent", name, Some(overview), Some(user.id), Some(item.id)).await?;
    let file = item.path.as_deref().and_then(|p| p.rsplit('/').next()).unwrap_or_default().replace('"', "");
    let encoded: String = file.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    let ascii: String = file.chars().map(|c| if c.is_ascii() && !c.is_ascii_control() { c } else { '_' }).collect();
    Ok(item.stream()?.with_header("content-disposition", format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}")).into())
}

/// `GET /items/{id}/file`
pub async fn file(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<UseApi<Response, media::Video>> {
    visible(&user, &id).await?.stream().map(Into::into)
}
