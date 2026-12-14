//! Playback: the media source a client starts from, the file itself, and the position reports.

use crate::extensions::{EventKind, PlaybackDecision, calls};
use std::collections::HashMap;

use laravel::http::NoContent;
use laravel::cache;
use laravel::config::Section;
use crate::openapi::UseApi;
use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde::Serialize;

use crate::config::transcoding::Transcoding;
use crate::hls;
use crate::hls::job;
use crate::jellyfin::api::dashboard::{PlayState, QueueItem};
use crate::jellyfin::api::remote::{self, Playing};
use crate::jellyfin::auth;
use crate::jellyfin::device_profile::DeviceProfile;
use crate::jellyfin::media;
use crate::jellyfin::stream_decision::{self, Choice, Method};
use crate::jellyfin::{resources, strings};
use crate::models::UserConfiguration;
use crate::models::{Activity, Event, Item, Playback, Resume, User, UserItem};
use crate::config::server::Server;

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct Report {
    item_id: String,
    position_ticks: Option<i64>,
    #[serde(default)]
    can_seek: bool,
    #[serde(default)]
    is_paused: bool,
    #[serde(default)]
    is_muted: bool,
    volume_level: Option<i32>,
    audio_stream_index: Option<i32>,
    subtitle_stream_index: Option<i32>,
    media_source_id: Option<String>,
    play_method: Option<String>,
    repeat_mode: Option<String>,
    playback_order: Option<String>,
    live_stream_id: Option<String>,
    #[schemars(extend("default" = []))]
    now_playing_queue: Option<Vec<QueueItem>>,
    playlist_item_id: Option<String>,
    pub play_session_id: Option<String>,
}

impl Report {
    /// The `PlayerStateInfo` a session shows, from the report's fields (request input cannot flatten).
    fn state(&self) -> PlayState {
        let default = PlayState::default();
        PlayState {
            position_ticks: self.position_ticks,
            can_seek: self.can_seek,
            is_paused: self.is_paused,
            is_muted: self.is_muted,
            volume_level: self.volume_level,
            audio_stream_index: self.audio_stream_index,
            subtitle_stream_index: self.subtitle_stream_index,
            media_source_id: self.media_source_id.clone(),
            play_method: self.play_method.clone(),
            repeat_mode: self.repeat_mode.clone().unwrap_or(default.repeat_mode),
            playback_order: self.playback_order.clone().unwrap_or(default.playback_order),
            live_stream_id: self.live_stream_id.clone(),
        }
    }
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StreamChoice {
    audio_stream_index: Option<u32>,
    subtitle_stream_index: Option<u32>,
    media_source_id: Option<String>,
    enable_direct_play: Option<bool>,
    enable_direct_stream: Option<bool>,
    enable_transcoding: Option<bool>,
    max_streaming_bitrate: Option<i64>,
}

/// The `PlaybackInfoDto` a client sends: only the keys the helpers below read, all optional.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct PlaybackInfoBody {
    device_profile: Option<DeviceProfile>,
    media_source_id: Option<String>,
    max_streaming_bitrate: Option<i64>,
    #[schemars(extend("default" = 0))]
    start_time_ticks: Option<i64>,
    audio_stream_index: Option<i64>,
    subtitle_stream_index: Option<i64>,
    enable_direct_play: Option<bool>,
    enable_direct_stream: Option<bool>,
    enable_transcoding: Option<bool>,
    #[schemars(extend("default" = true))]
    allow_video_stream_copy: Option<bool>,
    #[schemars(extend("default" = true))]
    allow_audio_stream_copy: Option<bool>,
    #[schemars(extend("default" = false))]
    always_burn_in_subtitle_when_transcoding: Option<bool>,
    max_audio_channels: Option<i64>,
}

/// `GET|POST /items/{id}/playback_info`: the item's one file as a media source, offered as HLS when the
/// client's `DeviceProfile` cannot play it as stored.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct PlaybackInfo {
    media_sources: Vec<resources::MediaSourceJson>,
    play_session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    error_code: Option<&'static str>,
}

pub async fn info(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(choice): Query<StreamChoice>, input: ValidRequest<PlaybackInfoBody>) -> laravel::Result<Json<PlaybackInfo>> {
    let id = resources::parse_id(&id).or_abort(404)?;
    let item = crate::jellyfin::api::items::find_visible(id, &user).await?;
    info_for(item, user, choice, input).await
}

/// `info` for the item already looked up (`None`: not found or not visible).
pub async fn info_for(item: Option<Item>, user: User, choice: StreamChoice, input: ValidRequest<PlaybackInfoBody>) -> laravel::Result<Json<PlaybackInfo>> {
    let mut item = item.or_abort(404)?;
    item.load(Item::media).await?;
    // Jellyfin answers 400 (ArgumentException) for the sources of an item that cannot have any.
    if !item.has_media_sources() {
        return Err(laravel::abort(400));
    }
    let (body, request) = input.into_parts();
    let play_session_id = laravel::str::random(32);
    // As Jellyfin's MediaInfoHelper: no sources, and NotAllowed, for a user without playback.
    if !user.policy.as_ref().is_none_or(|p| p.enable_media_playback) {
        return Ok(Json(PlaybackInfo { media_sources: Vec::new(), play_session_id, error_code: Some("NotAllowed") }));
    }
    // shortcut: a `redirect` decision plays as `allow`, until an extension needs to serve the stream from elsewhere.
    if let PlaybackDecision::Deny(reason) = calls::playback_start(item.id, user.id).await {
        tracing::info!(user = %user.id, item = %item.id, "playback refused: {reason}");
        return Ok(Json(PlaybackInfo { media_sources: Vec::new(), play_session_id, error_code: Some("NotAllowed") }));
    }
    let legacy = crate::jellyfin::api::dashboard::legacy_authorization().await?;
    let token = auth::token(&request, legacy).unwrap_or_default();
    let device_id = auth::auth_header(&request, legacy).and_then(|h| auth::field(h, "deviceid")).unwrap_or_default();
    let config = user.configuration.as_ref().map(|c| c.value().clone()).unwrap_or_default();
    let culture = resources::culture(&request).await?;
    let asked = choice.media_source_id.clone().or_else(|| body.media_source_id.clone());
    let mut sources = Vec::new();
    // The user's data and the parent are the same for every version: asked once.
    let tracks = crate::jellyfin::tracks::Context::of(&item, &user).await?;
    for version in super::versions::of(&item).await? {
        if asked.as_deref().and_then(resources::parse_id).is_none_or(|a| a == version.id) {
            let mut source = resources::media_source(&version, &culture);
            source.path = user.is_admin.then(|| resources::server_path(&version)).flatten();
            tracks.apply(&item, &config, std::slice::from_mut(&mut source));
            let ids = Ids { item: item.id, play_session_id: &play_session_id, device_id: &device_id, token: &token };
            let source = match &body.device_profile {
                Some(profile) if item.media_type() != "Audio" => decided(source, profile, &choice, &body, &config, &ids, asked.as_deref()),
                Some(_) => source_for(source, &version, &choice, &body, &play_session_id, &token),
                // As Jellyfin: without a DeviceProfile the stored source is returned untouched.
                None => resources::MediaSourceJson { required_http_headers: Some(HashMap::new()), formats: Some(Vec::new()), ..source },
            };
            sources.push(permitted(source, &user, item.media_type() == "Audio"));
        }
    }
    Ok(Json(PlaybackInfo { media_sources: sources, play_session_id, error_code: None }))
}

/// Jellyfin's MediaInfoHelper: a user without audio transcoding gets no transcode of audio, and a video needs one of
/// video transcoding, audio transcoding or remuxing; without one, nothing but direct play is offered.
fn permitted(mut source: resources::MediaSourceJson, user: &User, audio: bool) -> resources::MediaSourceJson {
    let p = resources::policy(user);
    if !p.enable_audio_playback_transcoding && (audio || (!p.enable_video_playback_transcoding && !p.enable_playback_remuxing)) {
        source.supports_transcoding = false;
        if !source.supports_direct_stream {
            source.transcoding_url = None;
            source.transcoding_container = None;
        }
    }
    source
}

/// One version's media source, made playable; its HLS URL names the version itself, so segments need no lookup.
fn source_for(mut source: resources::MediaSourceJson, item: &Item, choice: &StreamChoice, body: &PlaybackInfoBody, play_session_id: &str, token: &str) -> resources::MediaSourceJson {
    source.required_http_headers = Some(HashMap::new());
    source.formats = Some(Vec::new());
    let chosen = |key: Option<i64>, query: Option<u32>| query.or_else(|| key.and_then(|i| u32::try_from(i).ok()));
    let subtitle = chosen(body.subtitle_stream_index, choice.subtitle_stream_index);
    // As Jellyfin's MediaInfoHelper: with a MediaSourceId, the tracks asked for become the source's defaults,
    // which clients read back to tick their menus.
    if choice.media_source_id.is_some() || body.media_source_id.is_some() {
        if let Some(i) = chosen(body.audio_stream_index, choice.audio_stream_index) {
            source.default_audio_stream_index = i64::from(i);
        }
        if let Some(i) = subtitle {
            source.default_subtitle_stream_index = Some(i64::from(i));
        }
    }
    let mut burn = None;
    for stream in source.media_streams.iter_mut().filter(|s| s.kind == "Subtitle") {
        if stream.is_text_subtitle_stream {
            stream.delivery_method = Some("External".to_owned());
            stream.delivery_url = Some(format!("/Videos/{}/{}/Subtitles/{}/0/Stream.vtt?ApiKey={token}", item.id.simple(), item.id.simple(), stream.index.unwrap_or_default()));
        } else {
            // Image subtitles (PGS, DVD) cannot be sent apart: they are drawn into the HLS video.
            stream.delivery_method = Some("Encode".to_owned());
            burn = burn.or(subtitle.filter(|&i| stream.index == Some(i64::from(i))));
        }
    }
    // As Jellyfin: the body wins over the query, and a missing switch means enabled.
    let max_bitrate = body.max_streaming_bitrate.or(choice.max_streaming_bitrate);
    let transcode = body.enable_transcoding.or(choice.enable_transcoding).unwrap_or(true);
    source.supports_direct_stream &= body.enable_direct_stream.or(choice.enable_direct_stream).unwrap_or(true);
    source.supports_transcoding = transcode;
    let direct = body.enable_direct_play.or(choice.enable_direct_play).unwrap_or(true)
        && max_bitrate.is_none_or(|max| source.bitrate.unwrap_or(40_000_000) <= max)
        && direct_playable(body.device_profile.as_ref(), item);
    if burn.is_some() || !direct {
        source.supports_direct_play = false;
        source.supports_direct_stream = false;
    }
    if (burn.is_some() || !direct) && transcode {
        let id = item.id.simple();
        let (base, playlist) = if item.media_type() == "Audio" { ("audio", "main") } else { ("videos", "master") };
        // As Jellyfin's stream builder: without a choice, the transcode plays the user's default track.
        let audio = chosen(body.audio_stream_index, choice.audio_stream_index).or(u32::try_from(source.default_audio_stream_index).ok()).map_or(String::new(), |i| format!("&AudioStreamIndex={i}"));
        let burn = burn.map_or(String::new(), |i| format!("&SubtitleStreamIndex={i}"));
        source.transcoding_url = Some(format!("/{base}/{id}/{playlist}.m3u8?MediaSourceId={id}&PlaySessionId={play_session_id}{audio}{burn}&ApiKey={token}"));
        source.transcoding_sub_protocol = "hls".to_owned();
        source.transcoding_container = Some("ts".to_owned());
    }
    source
}

struct Ids<'a> {
    item: laravel::str::Uuid,
    play_session_id: &'a str,
    device_id: &'a str,
    token: &'a str,
}

/// A video source decided against the client's `DeviceProfile`, as Jellyfin's `SetDeviceSpecificData`.
fn decided(mut source: resources::MediaSourceJson, profile: &DeviceProfile, choice: &StreamChoice, body: &PlaybackInfoBody, config: &UserConfiguration, ids: &Ids, asked: Option<&str>) -> resources::MediaSourceJson {
    source.required_http_headers = Some(HashMap::new());
    source.formats = Some(Vec::new());
    let flag = |value: Option<bool>, query: Option<bool>, default: bool| value.or(query).unwrap_or(default);
    // As Jellyfin: the track indexes apply only to the source they were asked for.
    let this = asked.and_then(resources::parse_id).is_some_and(|a| resources::parse_id(&source.id) == Some(a));
    let index = |value: Option<i64>, query: Option<u32>| query.map(i64::from).or(value).filter(|_| this);
    let (direct_play, transcode) = (flag(body.enable_direct_play, choice.enable_direct_play, true), flag(body.enable_transcoding, choice.enable_transcoding, true));
    let (video_copy, audio_copy) = (flag(body.allow_video_stream_copy, None, true), flag(body.allow_audio_stream_copy, None, true));
    source.supports_direct_play &= direct_play;
    source.supports_direct_stream &= flag(body.enable_direct_stream, choice.enable_direct_stream, true) && video_copy;
    source.supports_transcoding &= transcode;
    let c = Choice {
        profile,
        audio_stream_index: index(body.audio_stream_index, choice.audio_stream_index),
        subtitle_stream_index: index(body.subtitle_stream_index, choice.subtitle_stream_index),
        max_bitrate: body.max_streaming_bitrate.or(choice.max_streaming_bitrate).or(profile.max_streaming_bitrate),
        max_audio_channels: body.max_audio_channels,
        // MediaOptions keeps direct play on: a refused one only clears `SupportsDirectPlay`, so its reasons are still read.
        enable_direct_play: true,
        enable_direct_stream: false,
        allow_video_stream_copy: video_copy,
        allow_audio_stream_copy: audio_copy,
        always_burn: body.always_burn_in_subtitle_when_transcoding.unwrap_or(false),
        by_language: config.audio_language_preference.as_deref().is_some_and(|l| !l.is_empty()),
        by_default: config.play_default_audio_track,
    };
    let mut plan = stream_decision::decide(&mut source, &c);
    let direct = plan.method == Method::DirectPlay;
    source.supports_direct_play = direct;
    source.supports_direct_stream = direct;
    source.supports_transcoding = plan.method == Method::DirectStream
        || source.transcoding_container.is_some()
        || profile.transcoding_profiles.iter().any(|t| t.kind.eq_ignore_ascii_case("Video") && t.context.as_deref().is_none_or(|x| x.eq_ignore_ascii_case("Streaming")));
    if !direct && (source.supports_transcoding || source.supports_direct_stream) {
        plan.method = Method::Transcode;
        let mut url = plan.url(&source, &ids.item.to_string(), ids.device_id, ids.play_session_id, ids.token);
        for (off, extra) in [(!video_copy, "&allowVideoStreamCopy=false"), (!audio_copy, "&allowAudioStreamCopy=false"), (plan.always_burn, "&alwaysBurnInSubtitleWhenTranscoding=true")] {
            if off {
                url.push_str(extra);
            }
        }
        source.transcoding_url = Some(url);
    }
    let ticks = body.start_time_ticks.unwrap_or(0);
    let snapshot = source.clone();
    for stream in source.media_streams.iter_mut().filter(|s| s.kind == "Subtitle") {
        let sp = stream_decision::subtitle_profile(&snapshot, stream, &profile.subtitle_profiles, plan.method, plan.container.as_deref(), plan.protocol.as_deref());
        if sp.method == "External" {
            let format = sp.format.as_deref().unwrap_or_default();
            stream.delivery_url = Some(format!("/Videos/{}/{}/Subtitles/{}/{ticks}/Stream.{format}?ApiKey={}", ids.item, snapshot.id, stream.index.unwrap_or_default(), ids.token));
            stream.is_external_url = Some(false);
        }
        stream.delivery_method = Some(sp.method);
    }
    source.default_audio_stream_index = plan.audio_stream_index.unwrap_or(source.default_audio_stream_index);
    // As Jellyfin: no subtitle track at all leaves the index out, where -1 means one is declined.
    source.default_subtitle_stream_index = plan.subtitle_stream_index;
    source
}

/// Whether a `DirectPlayProfiles` entry of the item's kind lists its container and codecs; without a profile, as a browser.
fn direct_playable(profile: Option<&DeviceProfile>, item: &Item) -> bool {
    let Some(profiles) = profile.and_then(|p| p.direct_play_profiles.as_deref()) else { return item.browser_playable() };
    let container = item.media_data().and_then(|m| m.container.as_deref()).unwrap_or("");
    let lists = |list: Option<&str>, value: &str| list.is_none_or(|l| l.is_empty() || value.is_empty() || resources::csv(l).iter().any(|v| v.eq_ignore_ascii_case(value)));
    let audio = item.media_type() == "Audio";
    let kind = if audio { "Audio" } else { "Video" };
    profiles.iter().any(|p| {
        p.kind == kind && lists(p.container.as_deref(), container) && (audio || lists(p.video_codec.as_deref(), item.codec("Video"))) && lists(p.audio_codec.as_deref(), item.codec("Audio"))
    })
}

/// The output of a request as the caller's session shapes it: its device, no transcoding for a user whose policy
/// forbids it, and the remote bitrate limit.
async fn shaped(request: &Request, user: &User, mut output: hls::Output) -> laravel::Result<hls::Output> {
    if let Ok(device) = auth::session(request).await {
        output.device_id = Some(device.device_id);
    }
    let policy = user.policy.clone().unwrap_or_default();
    output.force_copy = !policy.enable_video_playback_transcoding;
    // A local viewer has no limit: segments read the system settings only for a remote one.
    if crate::jellyfin::access::local(request.ip()).await? {
        return Ok(output);
    }
    let server = super::dashboard::section("system", laravel::config().section::<Server>()).await?;
    let limit = Some(policy.remote_client_bitrate_limit).filter(|l| *l > 0).or(server["RemoteClientBitrateLimit"].as_i64()).unwrap_or(0);
    if limit > 0 {
        output.video_bit_rate = Some(output.video_bit_rate.unwrap_or(limit).min(limit));
    }
    Ok(output)
}

/// `GET /videos/{id}/master.m3u8`, the variants to pick from, and `main.m3u8`: segments keep the query, which carries the token.
pub async fn playlist(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(output): Query<hls::Output>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Playlist>> {
    let item = crate::jellyfin::access::playable(&user, resources::parse_id(&id).or_abort(404)?).await?;
    let output = shaped(&request, &user, output).await?;
    let query = client_query(&request);
    if request.uri().path().to_ascii_lowercase().ends_with("/master.m3u8") {
        let token = crate::jellyfin::auth::token(&request, false).unwrap_or_default();
        let body = hls::master_playlist(&item, &output, &query, &token, &resources::culture(&request).await?, !crate::jellyfin::access::local(request.ip()).await?).await?;
        return Ok(body.with_header("content-type", "application/vnd.apple.mpegurl").into());
    }
    Ok(hls::playlist(&transcoding.ffprobe, &item, &output, |n, ext| format!("hls1/main/{n}.{ext}?{query}")).await?.with_header("content-type", "application/vnd.apple.mpegurl").into())
}

/// `GET /videos/{id}/hls/{playlist}/stream.m3u8`: the older layout, segments beside the playlist.
pub async fn legacy_playlist(Authenticated(user): Authenticated<User>, Params((id, _)): Params<(String, String)>, Query(output): Query<hls::Output>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Playlist>> {
    let item = crate::jellyfin::access::playable(&user, resources::parse_id(&id).or_abort(404)?).await?;
    let output = shaped(&request, &user, output).await?;
    let query = client_query(&request);
    Ok(hls::playlist(&transcoding.ffprobe, &item, &output, |n, ext| format!("{n}.{ext}?{query}")).await?.with_header("content-type", "application/vnd.apple.mpegurl").into())
}

fn client_query(request: &Request) -> String {
    request.extension::<crate::jellyfin::case::ClientQuery>().map_or_else(|| request.uri().query().unwrap_or_default().to_owned(), |q| q.0.clone())
}

/// The session a client names in its queries: its device and its play session.
#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PlayQuery {
    pub device_id: Option<String>,
    pub play_session_id: Option<String>,
}

/// `DELETE /videos/active_encodings`: stops the transcoded runs of the play session, else of the device.
pub async fn stop_encoding(Query(query): Query<PlayQuery>) -> NoContent {
    job::stop(&job::Owner { device: query.device_id, session: query.play_session_id }).await;
    NoContent
}

/// `GET /videos/{id}/hls1/{playlist}/{n}.ts|.mp4`; -1.mp4 is the fMP4 header.
pub async fn segment(Authenticated(user): Authenticated<User>, Params((id, _, segment)): Params<(String, String, String)>, Query(output): Query<hls::Output>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Video>> {
    let n: i64 = segment.split_once('.').and_then(|(n, _)| n.parse().ok()).or_abort(404)?;
    let item = crate::jellyfin::access::playable(&user, resources::parse_id(&id).or_abort(404)?).await?;
    let output = shaped(&request, &user, output).await?;
    let (bytes, mime) = hls::segment(&transcoding, &item, n, &output).await?;
    Ok(bytes.with_header("content-type", mime).into())
}

/// `GET /videos/{id}/stream[.{container}]`: the file as stored, with byte ranges for seeking.
pub async fn stream(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(choice): Query<StreamChoice>) -> laravel::Result<UseApi<Response, media::Video>> {
    let item = crate::jellyfin::access::playable(&user, resources::parse_id(&id).or_abort(404)?).await?;
    super::versions::pick(item, choice.media_source_id.as_deref()).await?.stream().map(Into::into)
}

/// `GET /videos/{id}/stream.{container}`: the container in the path is only a hint for players.
pub async fn stream_as(user: Authenticated<User>, Params((id, _)): Params<(String, String)>, choice: Query<StreamChoice>) -> laravel::Result<UseApi<Response, media::Video>> {
    stream(user, Params(id), choice).await
}

/// `POST /sessions/playing`: the item started.
pub async fn start(Authenticated(user): Authenticated<User>, input: ValidRequest<Report>) -> laravel::Result<NoContent> {
    let (report, request) = input.into_parts();
    let item = save(&user, &report, Event::Start).await?;
    calls::dispatch(EventKind::PlaybackStart, Some(user.id), Some(item.id), report.position_ticks);
    store_playing(&request, &item, report.state(), report.now_playing_queue.unwrap_or_default(), report.playlist_item_id).await?;
    log(&user, &item, &request, false).await?;
    Ok(NoContent)
}

/// `POST /sessions/playing/progress`: the position moved.
pub async fn progress(Authenticated(user): Authenticated<User>, input: ValidRequest<Report>) -> laravel::Result<NoContent> {
    let (report, request) = input.into_parts();
    if let Some(session) = &report.play_session_id {
        job::touch(session);
    }
    let item = save(&user, &report, Event::Progress).await?;
    calls::dispatch(EventKind::PlaybackProgress, Some(user.id), Some(item.id), report.position_ticks);
    store_playing(&request, &item, report.state(), report.now_playing_queue.unwrap_or_default(), report.playlist_item_id).await?;
    Ok(NoContent)
}

/// `POST /sessions/playing/stopped`: the item was left, so it may count as played.
pub async fn stopped(Authenticated(user): Authenticated<User>, input: ValidRequest<Report>) -> laravel::Result<NoContent> {
    if let Some(session) = input.play_session_id.clone() {
        job::stop(&job::Owner { device: None, session: Some(session) }).await;
    }
    let item = save(&user, &input, Event::Stop).await?;
    calls::dispatch(EventKind::PlaybackStop, Some(user.id), Some(item.id), input.position_ticks);
    forget_playing(input.request()).await?;
    log(&user, &item, input.request(), true).await?;
    Ok(NoContent)
}

/// Keeps what the caller's session plays for `/Sessions`; Jellyfin stops a playback silent for 5 minutes.
pub(crate) async fn playing(request: &Request, item: &Item, state: PlayState) -> laravel::Result<()> {
    store_playing(request, item, state, Vec::new(), None).await
}

/// As `playing`, with the queue and the PlaylistItemId the report carried.
pub(crate) async fn store_playing(request: &Request, item: &Item, state: PlayState, queue: Vec<QueueItem>, playlist_item_id: Option<String>) -> laravel::Result<()> {
    let session = auth::session(request).await?.id;
    let at = laravel::now().timestamp();
    let before: Option<Playing> = if state.is_paused { cache::get(&remote::key(session, "playing")).await? } else { None };
    let paused_at = state.is_paused.then(|| before.and_then(|b| b.paused_at).unwrap_or(at.as_second()));
    let now = Playing { item: item.id, state, checked_in: at.to_string(), queue, playlist_item_id, paused_at };
    cache::put(&remote::key(session, "playing"), now, 5.minutes()).await?;
    Ok(())
}

/// The caller's session plays nothing anymore.
pub(crate) async fn forget_playing(request: &Request) -> laravel::Result<()> {
    cache::forget(&remote::key(auth::session(request).await?.id, "playing")).await?;
    Ok(())
}

/// `POST /sessions/playing/ping`: keeps the transcoded runs of the play session alive.
pub async fn ping(Query(query): Query<PlayQuery>) -> NoContent {
    if let Some(session) = &query.play_session_id {
        job::touch(session);
    }
    NoContent
}

/// Jellyfin's start or stop line: the series or first artist before the name, then the device of the request.
pub(crate) async fn log(user: &User, item: &Item, request: &Request, stopped: bool) -> laravel::Result<()> {
    let media = match item.media_type() {
        kind @ ("Audio" | "Video") => kind,
        _ => "",
    };
    // Jellyfin logs other starts as "Playback" and drops their stops.
    let kind = match (media, stopped) {
        ("", true) => return Ok(()),
        ("", false) => "Playback".to_owned(),
        (media, true) => format!("{media}PlaybackStopped"),
        (media, false) => format!("{media}Playback"),
    };
    let mut name = item.name.clone();
    if let Some(series) = item.series_id.filter(|_| item.kind == "Episode")
        && let Some(series) = Item::find(series).await? {
            name = format!("{} - {name}", series.name);
        }
    if let Some(artist) = item.artists.as_ref().and_then(|a| a.first()) {
        name = format!("{artist} - {name}");
    }
    let device = auth::device(request).await?.device_name;
    let key = if stopped { "UserStoppedPlayingItemWithValues" } else { "UserStartedPlayingItemWithValues" };
    Activity::log(&kind, strings::server(key, &[&user.name, &name, &device]).await?, None, Some(user.id), Some(item.id)).await
}

/// Stores a report on the user's row for the item.
async fn save(user: &User, report: &Report, event: Event) -> laravel::Result<Item> {
    let item = Item::find(resources::parse_id(&report.item_id).or_abort(404)?).await?.or_abort(404)?;
    // A hidden item would show its details to the user through `/Sessions`.
    super::items::may_see(user, &item).await?.then_some(()).or_abort(404)?;
    let position_ms = report.position_ticks.map(resources::ms);
    UserItem::record(user.id, &item, Playback { position_ms, audio_stream_index: report.audio_stream_index, subtitle_stream_index: report.subtitle_stream_index, event, resume: resume().await? }).await?;
    Ok(item)
}

/// The server's resume thresholds, Jellyfin's defaults for any not set.
pub(crate) async fn resume() -> laravel::Result<Resume> {
    let system = super::dashboard::section("system", laravel::config().section::<Server>()).await?;
    let d = Resume::default();
    let n = |key: &str, fallback: i64| system[key].as_i64().unwrap_or(fallback);
    Ok(Resume {
        min_pct: n("MinResumePct", d.min_pct),
        max_pct: n("MaxResumePct", d.max_pct),
        min_duration_seconds: n("MinResumeDurationSeconds", d.min_duration_seconds),
        min_audiobook_minutes: n("MinAudiobookResume", d.min_audiobook_minutes),
        max_audiobook_minutes: n("MaxAudiobookResume", d.max_audiobook_minutes),
    })
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct TrackEvent {
    id: String,
    text: String,
    start_position_ticks: i64,
    end_position_ticks: i64,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct TrackEvents {
    track_events: Vec<TrackEvent>,
}

/// The cues of an SRT as Jellyfin's `TrackEvent`s, numbered from 1; a cue with a bad time line is skipped.
fn track_events(srt: &str) -> Vec<TrackEvent> {
    let srt = srt.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut events = Vec::new();
    for block in srt.split("\n\n").map(str::trim).filter(|b| !b.is_empty()) {
        let lines: Vec<&str> = block.lines().collect();
        let Some(at) = lines.iter().position(|l| l.contains("-->")) else { continue };
        let Some((start, end)) = lines[at].split_once("-->") else { continue };
        let end = end.split_whitespace().next().unwrap_or_default();
        let (Some(start_position_ticks), Some(end_position_ticks)) = (ticks(start), ticks(end)) else { continue };
        events.push(TrackEvent { id: (events.len() + 1).to_string(), text: lines[at + 1..].join("\n"), start_position_ticks, end_position_ticks });
    }
    events
}

/// `00:00:02,000` as ticks of 100 ns: 20000000.
fn ticks(time: &str) -> Option<i64> {
    let (hms, ms) = time.trim().split_once([',', '.'])?;
    let [h, m, s]: [i64; 3] = hms.split(':').map(|p| p.parse().ok()).collect::<Option<Vec<_>>>()?.try_into().ok()?;
    Some(((h * 3600 + m * 60 + s) * 1000 + ms.parse::<i64>().ok()?) * 10_000)
}

/// `GET /videos/{id}/{source}/subtitles/{index}[/{start}]/stream.{format}`: a text track converted by ffmpeg.
pub async fn subtitles(Authenticated(user): Authenticated<User>, Params((id, _, index, file)): Params<(String, String, u32, String)>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Text>> {
    let item = crate::jellyfin::access::playable(&user, resources::parse_id(&id).or_abort(404)?).await?;
    let format = file.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    let mime = match format.as_str() {
        "vtt" => "text/vtt",
        "srt" => "application/x-subrip",
        "ass" | "ssa" => "text/x-ssa",
        "js" => "application/json",
        "sup" => "application/octet-stream",
        _ => "text/plain",
    };
    // The JSON events are made from the SRT of the track.
    let js = format == "js";
    let format = if js { "srt" } else { format.as_str() };
    let streams = item.media_data().map(|m| m.streams.as_slice()).or_abort(404)?;
    let stream = streams.iter().find(|s| s.kind == "Subtitle" && s.index == Some(i64::from(index))).or_abort(404)?;
    let (path, index) = match stream.path.as_deref().filter(|_| stream.is_external) {
        Some(external) if stream.uploaded => (crate::models::disk_file("local", external)?, None),
        Some(external) => (crate::models::media_file(external)?, None),
        None => (item.local_path()?, Some(crate::models::file_index(streams, i64::from(index)) as u32)),
    };
    // A PGS track cannot be muxed beside text tracks: the sup batch holds only the requested track.
    let texts: Vec<u32> = streams.iter()
        .filter(|s| format != "sup" && s.kind == "Subtitle" && !s.is_external && resources::TEXT_SUBTITLE_CODECS.contains(&s.codec.as_deref().unwrap_or_default()))
        .filter_map(|s| s.index).map(|i| crate::models::file_index(streams, i) as u32).collect();
    if let (Some(index), "sup") = (index, format) {
        // Streamed: a PGS track is often tens of megabytes, over what the disk reads into memory.
        let key = hls::subtitle_track(&transcoding.ffmpeg, &path, item.id, index, &texts, format).await?;
        return Ok(laravel::storage::disk("local")?.response(&key)?.content_type(mime).into_response().into());
    }
    let bytes = hls::subtitles(&transcoding.ffmpeg, &path, item.id, index, &texts, format).await?;
    if js {
        let events = track_events(&String::from_utf8_lossy(&bytes));
        return Ok(Json(TrackEvents { track_events: events }).into_response().with_header("content-type", mime).into());
    }
    Ok(bytes.with_header("content-type", mime).into())
}

/// The same route with the start position, which we ignore: players seek within the whole track.
pub async fn subtitles_from(user: Authenticated<User>, Params((id, source, index, _, file)): Params<(String, String, u32, i64, String)>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Text>> {
    subtitles(user, Params((id, source, index, file)), transcoding).await
}

#[cfg(test)]
mod tests {
    use super::track_events;

    #[test]
    fn srt_cues_become_numbered_track_events_in_ticks() {
        let events = track_events("\u{feff}1\r\n00:00:02,000 --> 00:00:06,000\r\nBonjour\r\nLa suite\r\n\r\n2\n00:01:00,500 --> 00:01:01,000 X1:0\nSalut\n");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].id, "1");
        assert_eq!((events[0].start_position_ticks, events[0].end_position_ticks), (20_000_000, 60_000_000));
        assert_eq!(events[0].text, "Bonjour\nLa suite");
        assert_eq!((events[1].id.as_str(), events[1].start_position_ticks), ("2", 605_000_000));
    }
}
