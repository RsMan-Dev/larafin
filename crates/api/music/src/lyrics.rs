use std::path::Path;

use laravel::axum::body::Bytes;
use laravel::http::NoContent;
use laravel::prelude::*;
use serde::Serialize;

use larafin_media_answers::media;
use larafin_db::{AdminPolicy, Item, User};
use larafin_ids::parse_id;
use larafin_json::Json;
use larafin_lyrics::{save_lyrics, sync_stream, text_of};
use larafin_openapi::UseApi;

use crate::files::{clear, remove_beside_track};
use crate::lrc::{Lyrics, parse_lrc};

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LyricQuery {
    file_name: Option<String>,
}

/// Jellyfin's `RemoteLyricInfoDto`, for the API's shape only.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct RemoteLyrics {
    id: String,
    provider_name: String,
    lyrics: Lyrics,
}

/// `GET /audio/{id}/lyrics`: the uploaded text, else the `.lrc` or `.txt` beside the track, else an extension's, or 404.
pub async fn lyrics(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Lyrics>> {
    let item = larafin_item_query::extras::visible(&user, &id).await?;
    if item.kind != "Audio" {
        return Err(laravel::abort(404));
    }
    let text = match text_of(&item).await? {
        Some(text) => text,
        None => larafin_extensions::find_lyrics(&item).await.or_abort(404)?,
    };
    Ok(Json(parse_lrc(&text)))
}

/// `POST /audio/{id}/lyrics?fileName=x.lrc`: the body is the text, kept on the local disk.
pub async fn store(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(query): Query<LyricQuery>, UseApi(body, _): UseApi<Bytes, media::Text>) -> laravel::Result<Json<Lyrics>> {
    let item = editable(&user, &id).await?;
    // As Jellyfin's UploadLyrics: a file name with an extension, and a body.
    let name = query.file_name.filter(|n| Path::new(n).extension().is_some()).or_abort(400)?;
    (!body.is_empty()).then_some(()).or_abort(400)?;
    let ext = if name.to_ascii_lowercase().ends_with(".txt") { "txt" } else { "lrc" };
    clear(&item).await?;
    save_lyrics(item, ext, &body).await?;
    Ok(Json(parse_lrc(&String::from_utf8_lossy(&body))))
}

/// `DELETE /audio/{id}/lyrics`: removes the uploaded text only.
pub async fn destroy(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<NoContent> {
    let item = editable(&user, &id).await?;
    clear(&item).await?;
    remove_beside_track(&item).await?;
    sync_stream(item).await?;
    Ok(NoContent)
}

/// Remote lyric providers: none is configured, so no lookup finds or fetches anything.
pub async fn no_provider(Authenticated(user): Authenticated<User>) -> laravel::Result<NoContent> {
    user.authorize(AdminPolicy::manage_lyrics, ()).await?;
    Err(laravel::abort(404))
}

/// `GET /Audio/{id}/RemoteSearch/Lyrics`: Jellyfin ships no lyrics provider, so nothing to offer.
pub async fn remote_lyrics(Authenticated(user): Authenticated<User>) -> laravel::Result<Json<Vec<RemoteLyrics>>> {
    user.authorize(AdminPolicy::manage_lyrics, ()).await?;
    Ok(Json(Vec::new()))
}

async fn editable(user: &User, id: &str) -> laravel::Result<Item> {
    user.authorize(AdminPolicy::manage_lyrics, ()).await?;
    Item::find(parse_id(id).or_abort(404)?).await?.filter(|i| i.kind == "Audio").or_abort(404)
}
