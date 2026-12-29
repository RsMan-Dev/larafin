//! The HLS playlists and segments of a film, under the legacy URLs Jellyfin's clients use.

use laravel::config::Section;
use laravel::container::Inject;
use laravel::prelude::*;

use larafin_media_answers::media;
use larafin_db::{Channel, User};
use larafin_link::Links;
use larafin_openapi::UseApi;
use larafin_playback::{MasterSource, client_query, segment_number, shaped};
use larafin_settings::Transcoding;

/// `GET /videos/{id}/hls/{playlist}/stream.m3u8`: the older layout, segments beside the playlist.
pub async fn legacy_playlist(Authenticated(user): Authenticated<User>, Params((id, _)): Params<(String, String)>, Query(output): Query<larafin_hls::Output>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Playlist>> {
    let item = larafin_item_query::playable(&user, larafin_ids::parse_id(&id).or_abort(404)?).await?;
    let output = shaped(&request, &user, output).await?;
    tracing::info!(item = %id, device = ?output.device_id, play_session = ?output.play_session_id, master = false, "hls playlist requested");
    let query = client_query(&request);
    Ok(larafin_hls::playlist(&transcoding.ffprobe, &item, &output, |n, ext, _| format!("{n}.{ext}?{query}")).await?.with_header("content-type", "application/vnd.apple.mpegurl").into())
}

/// `GET /videos/{id}/live.m3u8`: a film's event playlist, whose segments are the legacy `hls/{id}/` URLs; a channel goes to `live_tv::playlist`.
pub async fn live(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(output): Query<larafin_hls::Output>, Query(source): Query<MasterSource>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Playlist>> {
    let item_id = larafin_ids::parse_id(&id).or_abort(404)?;
    if Channel::find(item_id).await?.is_some() {
        return larafin_live_playback::playlist(Authenticated(user), Params(id), Query(output), Query(source), transcoding, request).await;
    }
    let item = larafin_item_query::playable(&user, item_id).await?;
    let output = shaped(&request, &user, output).await?;
    tracing::info!(item = %id, device = ?output.device_id, play_session = ?output.play_session_id, master = false, "hls playlist requested");
    let legacy = legacy_id(&item_id.simple().to_string(), &user.id.simple().to_string(), output.play_session_id.as_deref().unwrap_or_default())?;
    let query = format!("{}&UserId={}", client_query(&request), user.id.simple());
    let body = larafin_hls::playlist(&transcoding.ffprobe, &item, &output, |n, ext, _| format!("hls/{legacy}/{n}.{ext}?{query}")).await?;
    // As Jellyfin's WaitForMinimumSegmentCount, the answer waits until the first segments are made; like it, no limit but the request's.
    for n in 0..output.min_segments.unwrap_or_default().min(body.matches("#EXTINF:").count() as i64) {
        larafin_hls::segment(&transcoding, &item, n, &output, &mut larafin_timing::Timing::start(n)).await?;
    }
    Ok(body.with_header("content-type", "application/vnd.apple.mpegurl").into())
}

/// The name of a film's legacy playlist: an HMAC of the item, the user it was issued to and the play session under the
/// application key, so only a playlist this server gave out names one. Segments check it instead of authenticating.
fn legacy_key() -> laravel::Result<String> {
    laravel::config().app.key.clone().or_abort(500)
}

fn legacy_id(item: &str, user: &str, play_session: &str) -> laravel::Result<String> {
    Ok(laravel_core::crypt::hmac::sign(legacy_key()?.as_bytes(), [item, user, play_session]))
}

/// The user a legacy segment URL was issued to, so its limits are that user's.
#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct LegacyOwner {
    user_id: Option<String>,
}

/// `GET /videos/{id}/hls/{playlist}/{n}.ts|.mp4`: a film's legacy segment, unauthenticated as Jellyfin's, but only
/// under the playlist id `live.m3u8` issued to the user named in it. A channel's `live` segment keeps its authentication.
pub async fn legacy_segment(Params((id, playlist, segment)): Params<(String, String, String)>, Query(output): Query<larafin_hls::Output>, Query(owner): Query<LegacyOwner>, transcoding: Section<Transcoding>, links: Inject<Links>, request: Request) -> laravel::Result<UseApi<Response, media::Video>> {
    let requested = std::time::Instant::now();
    if playlist == "live" {
        let user = larafin_accounts::user_of(&request).await?.ok_or_else(|| laravel::abort(401))?;
        return larafin_live_playback::segment(Authenticated(user), Params((id, playlist, segment)), Query(output), transcoding, links, request).await;
    }
    let item_id = larafin_ids::parse_id(&id).or_abort(404)?;
    let owner_id = larafin_ids::parse_id(owner.user_id.as_deref().unwrap_or_default()).or_abort(404)?;
    let parts = [item_id.simple().to_string(), owner_id.simple().to_string(), output.play_session_id.clone().unwrap_or_default()];
    if !laravel_core::crypt::hmac::verify(legacy_key()?.as_bytes(), &parts, &playlist) {
        return Err(laravel::abort(404));
    }
    let user = User::find(owner_id).await?.or_abort(404)?;
    let n = segment_number(&segment)?;
    let mut timing = larafin_timing::Timing::start(n);
    let item = larafin_item_query::playable(&user, item_id).await?;
    timing.mark("playable");
    let output = shaped(&request, &user, output).await?;
    timing.mark("shaped");
    let (bytes, mime) = larafin_hls::segment(&transcoding, &item, n, &output, &mut timing).await?;
    Ok(larafin_hls::response(links, bytes, mime, n, &output, requested).into())
}
