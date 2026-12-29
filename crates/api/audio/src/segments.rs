use laravel::config::Section;
use laravel::prelude::*;

use larafin_media_answers::media;
use larafin_db::User;
use larafin_item_query::playable;
use larafin_openapi::UseApi;
use larafin_playback::mime;
use larafin_settings::Transcoding;

use crate::options::input_options;

/// `GET /audio/{id}/hls1/{playlist}/{n}.{container}`: one segment of the track.
pub async fn segment(Authenticated(user): Authenticated<User>, Params((id, _, file)): Params<(String, String, String)>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Audio>> {
    let (n, format) = file.rsplit_once('.').or_abort(404)?;
    part(&user, &id, n, format, &transcoding.ffmpeg).await.map(Into::into)
}

/// `GET /audio/{id}/hls/{n}/stream.{container}`: the older layout, each segment as `stream.aac` or `stream.mp3`.
pub async fn legacy_segment(Authenticated(user): Authenticated<User>, Params((id, n, format)): Params<(String, String, String)>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Audio>> {
    // Jellyfin only routes stream.mp3 and stream.aac (HlsSegmentController.cs:55-56).
    if !matches!(format.as_str(), "mp3" | "aac") {
        return Err(laravel::abort(404));
    }
    part(&user, &id, &n, &format, &transcoding.ffmpeg).await.map(Into::into)
}

async fn part(user: &User, id: &str, n: &str, format: &str, ffmpeg: &str) -> laravel::Result<Response> {
    let n: u32 = n.parse().ok().or_abort(404)?;
    let item = playable(user, larafin_ids::parse_id(id).or_abort(404)?).await?;
    Ok(larafin_hls::audio_segment(ffmpeg, &item.local_path()?, item.id, n, format, &input_options(&item)).await?.with_header("content-type", mime(format)))
}
