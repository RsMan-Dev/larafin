//! The HLS side of a playback: the playlists a client asks for, the segments of each, and the output a request shapes.

use laravel::config::Section;
use laravel::container::Inject;
use laravel::prelude::*;

use larafin_db::User;
use larafin_link::Links;
use larafin_media_answers::media;
use larafin_openapi::UseApi;
use larafin_settings::Transcoding;

/// The output of a request as the caller's session shapes it: its device, no transcoding for a user whose policy
/// forbids it, and the remote bitrate limit.
pub async fn shaped(request: &Request, user: &User, mut output: larafin_hls::Output) -> laravel::Result<larafin_hls::Output> {
    if let Ok(device) = larafin_accounts::session(request).await {
        output.device_id = Some(device.device_id);
    }
    let policy = user.policy.clone().unwrap_or_default();
    output.force_copy = !policy.enable_video_playback_transcoding;
    // A local viewer has no limit: segments read the system settings only for a remote one.
    if larafin_accounts::local(request.ip()).await? {
        return Ok(output);
    }
    let server = laravel::resolve::<larafin_preferences::Preferences>().await?.section("system").await?;
    let limit = Some(policy.remote_client_bitrate_limit).filter(|l| *l > 0).or(server["RemoteClientBitrateLimit"].as_i64()).unwrap_or(0);
    if limit > 0 {
        output.video_bit_rate = Some(output.video_bit_rate.unwrap_or(limit).min(limit));
    }
    Ok(output)
}

/// `GET /videos/{id}/master.m3u8`, the variants to pick from, and `main.m3u8`: segments keep the query, which carries the token.
pub async fn playlist(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(output): Query<larafin_hls::Output>, Query(source): Query<MasterSource>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Playlist>> {
    let item = larafin_item_query::playable(&user, larafin_ids::parse_id(&id).or_abort(404)?).await?;
    let output = shaped(&request, &user, output).await?;
    let query = client_query(&request);
    let master = request.uri().path().to_ascii_lowercase().ends_with("/master.m3u8");
    tracing::info!(item = %id, device = ?output.device_id, play_session = ?output.play_session_id, master, "hls playlist requested");
    if master {
        // Jellyfin's DynamicHlsController takes the media version as required on the master playlist only.
        source.media_source_id.or_abort(400)?;
        let token = larafin_accounts::token(&request, false).unwrap_or_default();
        let body = larafin_hls::master_playlist(&item, &output, &query, &token, &larafin_item_resources::culture(&request).await?, !larafin_accounts::local(request.ip()).await?).await?;
        return Ok(body.with_header("content-type", "application/vnd.apple.mpegurl").into());
    }
    Ok(larafin_hls::playlist(&transcoding.ffprobe, &item, &output, |n, ext, ticks| format!("hls1/main/{n}.{ext}?{query}{ticks}")).await?.with_header("content-type", "application/vnd.apple.mpegurl").into())
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MasterSource {
    pub media_source_id: Option<String>,
}

pub fn client_query(request: &Request) -> String {
    request.extension::<larafin_casing::ClientQuery>().map_or_else(|| request.uri().query().unwrap_or_default().to_owned(), |q| q.0.clone())
}

/// `GET /videos/{id}/hls1/{playlist}/{n}.ts|.mp4`; -1.mp4 is the fMP4 header.
pub async fn segment(Authenticated(user): Authenticated<User>, Params((id, _, segment)): Params<(String, String, String)>, Query(output): Query<larafin_hls::Output>, transcoding: Section<Transcoding>, links: Inject<Links>, request: Request) -> laravel::Result<UseApi<Response, media::Video>> {
    let requested = std::time::Instant::now();
    let n = segment_number(&segment)?;
    let mut timing = larafin_timing::Timing::start(n);
    if output.start_time_ticks.is_some_and(|t| t > 0) {
        return Err(laravel::abort(400));
    }
    let item = larafin_item_query::playable(&user, larafin_ids::parse_id(&id).or_abort(404)?).await?;
    timing.mark("playable");
    let output = shaped(&request, &user, output).await?;
    timing.mark("shaped");
    let (bytes, mime) = larafin_hls::segment(&transcoding, &item, n, &output, &mut timing).await?;
    Ok(larafin_hls::response(links, bytes, mime, n, &output, requested).into())
}

pub fn segment_number(segment: &str) -> laravel::Result<i64> {
    segment.split_once('.').and_then(|(n, _)| n.parse().ok()).or_abort(404)
}
