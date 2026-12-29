use laravel::config::Section;
use laravel::prelude::*;

use larafin_media_answers::media;
use larafin_db::User;
use larafin_item_query::playable;
use larafin_openapi::UseApi;
use larafin_playback::mime;
use larafin_settings::Transcoding;

use crate::options::input_options;
use crate::stored::{container, file_response, listed};

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Stream {
    container: Option<String>,
    #[serde(rename = "static")]
    is_static: Option<bool>,
}

/// `GET /audio/{id}/stream`: the file as stored, with byte ranges for seeking, or a transcode in `Container`.
pub async fn stream(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(q): Query<Stream>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Audio>> {
    as_container(&user, &id, q.container.as_deref(), q.is_static.unwrap_or_default(), &transcoding.ffmpeg).await
}

/// `GET /audio/{id}/stream.{container}`: the container asked for in the path, as `stream` takes it from the query.
pub async fn stream_as(Authenticated(user): Authenticated<User>, Params((id, container)): Params<(String, String)>, Query(q): Query<Stream>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Audio>> {
    as_container(&user, &id, Some(&container), q.is_static.unwrap_or_default(), &transcoding.ffmpeg).await
}

/// The file when it is already in `container` or `static` asks for it, else a transcode in `container`.
async fn as_container(user: &User, id: &str, asked: Option<&str>, is_static: bool, ffmpeg: &str) -> laravel::Result<UseApi<Response, media::Audio>> {
    let item = playable(user, larafin_ids::parse_id(id).or_abort(404)?).await?;
    match asked {
        // shortcut: only the container is honoured, not the codec, bit rate or channel options of AudioHelper; upgrade: port AudioHelper's decision.
        Some(wanted) if !is_static && !listed(wanted, container(&item), item.codec("Audio")) => {
            let bytes = larafin_hls::encode_audio(ffmpeg, &item.local_path()?, wanted, None, &input_options(&item)).await?;
            Ok(bytes.with_header("content-type", mime(wanted)).into())
        }
        _ => file_response(&item, mime(container(&item))).map(Into::into),
    }
}
