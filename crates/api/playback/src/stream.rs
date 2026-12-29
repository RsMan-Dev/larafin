//! The file a client streams: the stream itself, and the stop of its transcoded runs.

use laravel::config::Section;
use laravel::http::NoContent;
use laravel::prelude::*;

use larafin_media_answers::media;
use larafin_db::User;
use larafin_link::Links;
use larafin_openapi::UseApi;
use larafin_playback::StreamChoice;
use larafin_settings::Transcoding;

/// `DELETE /videos/active_encodings`: stops the transcoded runs of the play session, else of the device. Jellyfin
/// requires both queries to be non-empty.
pub async fn stop_encoding(Query(query): Query<StopQuery>) -> laravel::Result<NoContent> {
    let device = query.device_id.filter(|d| !d.is_empty()).or_abort(400)?;
    let session = query.play_session_id.filter(|s| !s.is_empty()).or_abort(400)?;
    larafin_hls::stop(&larafin_hls::Owner { device: Some(device), session: Some(session) }).await?;
    Ok(NoContent)
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StopQuery {
    device_id: Option<String>,
    play_session_id: Option<String>,
}

/// `GET /videos/{id}/stream[.{container}]`: the file as stored when `Static` asks for it, else a progressive transcode.
pub async fn stream(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(choice): Query<StreamChoice>, Query(output): Query<larafin_hls::Output>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Video>> {
    video_stream(&user, &id, &choice, output, &transcoding, None, &request).await.map(Into::into)
}

/// `GET /videos/{id}/stream.{container}`: the container in the path is the transcode's container.
pub async fn stream_as(Authenticated(user): Authenticated<User>, Params((id, container)): Params<(String, String)>, Query(choice): Query<StreamChoice>, Query(output): Query<larafin_hls::Output>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Video>> {
    video_stream(&user, &id, &choice, output, &transcoding, Some(&container), &request).await.map(Into::into)
}

/// The version's file for `Static`, else its progressive transcode, as Jellyfin's `GetVideoStream` answers.
async fn video_stream(user: &User, id: &str, choice: &StreamChoice, output: larafin_hls::Output, transcoding: &Transcoding, container: Option<&str>, request: &Request) -> laravel::Result<Response> {
    let links = laravel::resolve::<Links>().await?;
    let item = larafin_item_query::playable(user, larafin_ids::parse_id(id).or_abort(404)?).await?;
    let version = larafin_playback::pick(item, choice.media_source_id.as_deref()).await?;
    if choice.is_static.unwrap_or_default() {
        if static_gone(&links, output.play_session_id.as_deref()) {
            return Err(laravel::abort(410));
        }
        let Some(session) = output.play_session_id.clone() else {
            return version.stream();
        };
        // A play session's direct stream ends early once the session ends (see `static_stream`).
        let range = larafin_playback::requested_range(request.method(), request.headers());
        return larafin_playback::serve(&version.local_path()?, version.file_content_type(), range, session, links).await;
    }
    let mime = match container {
        Some("mp4" | "m4v") => "video/mp4",
        Some("ts") => "video/mp2t",
        _ => "video/x-matroska",
    };
    if !laravel::storage::disk("media")?.exists(version.path.as_deref().or_abort(404)?).await? {
        return Err(laravel::abort(404));
    }
    let streamed = larafin_hls::progressive(transcoding, &version, &output, container.unwrap_or("mkv")).await?;
    Ok(streamed.content_type(mime).into_response())
}

/// Whether a static (direct) stream of this play session must not start: its stream was ended at a stall (`Links::end`),
/// and the player is to ask PlaybackInfo again. A request without a play session is never gone.
fn static_gone(links: &Links, play_session: Option<&str>) -> bool {
    play_session.is_some_and(|session| links.ended(session))
}

#[cfg(test)]
mod tests {
    use super::static_gone;

    #[test]
    fn an_ended_play_session_is_gone_for_a_static_stream() {
        let links = larafin_link::Links::default();
        assert!(!static_gone(&links, None));
        assert!(!static_gone(&links, Some("static-gone-live")));
        links.end("static-gone-ended");
        assert!(static_gone(&links, Some("static-gone-ended")));
        assert!(!static_gone(&links, Some("static-gone-live")));
    }
}
