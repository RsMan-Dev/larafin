//! The HLS playlist and segments of a live channel: a channel plays through `live_tv`; anything else goes to `playback`.

use laravel::config::Section;
use laravel::container::Inject;
use laravel::prelude::*;

use larafin_media_answers::media;
use larafin_db::{AdminPolicy, User};
use larafin_link::Links;
use larafin_openapi::UseApi;
use larafin_settings::Transcoding;

/// `GET /videos/{id}/{master,main,live}.m3u8`: a channel plays live through `live_tv::hls`; anything else goes to `playback::playlist`.
pub async fn playlist(Authenticated(me): Authenticated<User>, Params(id): Params<String>, output: Query<larafin_hls::Output>, source: Query<larafin_playback::MasterSource>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Playlist>> {
    let Some(channel) = larafin_live_tv::find_channel(&id).await? else {
        return larafin_playback::playlist(Authenticated(me), Params(id), output, source, transcoding, request).await;
    };
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let query = request.uri().query().unwrap_or_default().to_owned();
    let body = if request.uri().path().ends_with("/master.m3u8") {
        format!("#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=8160000,CODECS=\"avc1.640028,mp4a.40.2\"\nlive.m3u8?{query}\n")
    } else {
        larafin_live_tv::playlist(&channel, &query).await?
    };
    Ok(body.with_header("content-type", "application/vnd.apple.mpegurl").into())
}

/// `GET /videos/{id}/hls/live/{n}.ts`: a live segment; other HLS segments go to `playback::segment`.
pub async fn segment(Authenticated(me): Authenticated<User>, Params((id, playlist, segment)): Params<(String, String, String)>, output: Query<larafin_hls::Output>, transcoding: Section<Transcoding>, links: Inject<Links>, request: Request) -> laravel::Result<UseApi<Response, media::Video>> {
    if playlist == "live"
        && let Some(channel) = larafin_live_tv::find_channel(&id).await? {
            me.authorize(AdminPolicy::live_tv_access, ()).await?;
            let n: u32 = segment.trim_end_matches(".ts").parse().ok().or_abort(404)?;
            return Ok(larafin_live_tv::segment(channel.id, n).await?.with_header("content-type", "video/mp2t").into());
        }
    larafin_playback::segment(Authenticated(me), Params((id, playlist, segment)), output, transcoding, links, request).await}
