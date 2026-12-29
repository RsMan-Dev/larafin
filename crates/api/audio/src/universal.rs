use laravel::config::Section;
use laravel::prelude::*;

use larafin_media_answers::media;
use larafin_db::User;
use larafin_item_query::playable;
use larafin_openapi::UseApi;
use larafin_playback::{mime, shaped};
use larafin_settings::Transcoding;

use crate::options::input_options;
use crate::stored::{as_stored, container, file_response};

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Universal {
    #[serde(default)]
    pub(crate) container: String,
    pub(crate) transcoding_container: Option<String>,
    #[serde(default)]
    pub(crate) transcoding_protocol: String,
    pub(crate) max_audio_channels: Option<i64>,
    pub(crate) max_audio_sample_rate: Option<i64>,
    pub(crate) max_audio_bit_depth: Option<i64>,
    pub(crate) max_streaming_bitrate: Option<i64>,
}

/// `GET /audio/{id}/universal`: the file as stored when `Container` takes it (see `as_stored`), else HLS when
/// `TranscodingProtocol` is `hls`, else a transcode in `TranscodingContainer` (mp3 unless aac or opus).
pub async fn universal(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(q): Query<Universal>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Audio>> {
    let item = playable(&user, larafin_ids::parse_id(&id).or_abort(404)?).await?;
    // Jellyfin's ArgumentException for an item without media sources is a 400.
    if !item.has_media_sources() {
        return Err(laravel::abort(400));
    }
    if let Some(output) = as_stored(&item, &q) {
        // Under HLS the file is served as it is; a direct stream into another container is a copy into it.
        if q.transcoding_protocol == "hls" || output.eq_ignore_ascii_case(container(&item)) {
            return file_response(&item, mime(&output)).map(Into::into);
        }
        let options = larafin_hls::Options { copy: true, ..input_options(&item) };
        let bytes = larafin_hls::encode_audio(&transcoding.ffmpeg, &item.local_path()?, &output, None, &options).await?;
        return Ok(bytes.with_header("content-type", mime(&output)).into());
    }
    if q.transcoding_protocol == "hls" {
        // As Jellyfin: the audio master playlist, whose variant is `main.m3u8` with the same query.
        let output = shaped(&request, &user, larafin_hls::Output { max_audio_channels: q.max_audio_channels, audio_sample_rate: q.max_audio_sample_rate, audio_bit_rate: q.max_streaming_bitrate, ..Default::default() }).await?;
        let token = larafin_accounts::token(&request, false).unwrap_or_default();
        let remote = !larafin_accounts::local(request.ip()).await?;
        let body = larafin_hls::master_playlist(&item, &output, request.uri().query().unwrap_or_default(), &token, &larafin_item_resources::culture(&request).await?, remote).await?;
        return Ok(body.with_header("content-type", "application/vnd.apple.mpegurl").into());
    }
    let format = q.transcoding_container.as_deref().unwrap_or("mp3");
    let options = larafin_hls::Options { max_channels: q.max_audio_channels, bit_rate: q.max_streaming_bitrate, sample_rate: q.max_audio_sample_rate, ..input_options(&item) };
    let bytes = larafin_hls::encode_audio(&transcoding.ffmpeg, &item.local_path()?, format, None, &options).await?;
    Ok(bytes.with_header("content-type", mime(format)).into())
}
