use base64::Engine;
use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::storage;
use laravel::validation::Valid;

use larafin_db::{AdminPolicy, User};
use larafin_subtitle_files::keep;

use crate::access::editable;

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct Upload {
    language: String,
    format: String,
    #[serde(default)]
    is_forced: bool,
    #[serde(default)]
    is_hearing_impaired: bool,
    data: String,
}

/// `POST /videos/{id}/subtitles`: kept on the local disk, the library stays read-only.
pub async fn upload(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Valid(input): Valid<Upload>) -> laravel::Result<NoContent> {
    let mut item = editable(&user, &id).await?;
    let format = input.format.to_ascii_lowercase();
    if !["srt", "vtt", "ass", "ssa", "sub"].contains(&format.as_str()) {
        return Err(laravel::abort(400));
    }
    let bytes = base64::engine::general_purpose::STANDARD.decode(input.data.trim()).ok().or_abort(400)?;
    keep(&mut item, input.language, format, input.is_forced, input.is_hearing_impaired, bytes).await?;
    Ok(NoContent)
}

/// `DELETE /videos/{id}/subtitles/{index}`: only tracks added here; files beside the video are the library's.
/// Admins only, as Jellyfin's `RequiresElevation`; an unknown index is a 204 with no effect.
pub async fn destroy(Authenticated(user): Authenticated<User>, Params((id, index)): Params<(String, i64)>) -> laravel::Result<NoContent> {
    user.authorize(AdminPolicy::manage, ()).await?;
    let mut item = editable(&user, &id).await?;
    let mut media = item.media_data().cloned().or_abort(404)?;
    let Some(at) = media.streams.iter().position(|s| s.index == Some(index) && s.kind == "Subtitle") else { return Ok(NoContent) };
    if !media.streams[at].uploaded {
        return Err(laravel::abort(400));
    }
    let removed = media.streams.remove(at);
    let disk = storage::disk("local")?;
    if let Some(path) = removed.path && disk.exists(&path).await? {
        disk.delete(&path).await?;
    }
    item.save_media(media).await?;
    Ok(NoContent)
}
