//! Playback: the media source a client starts from, the file itself, and the position reports.

use crate::extensions::{EventKind, PlaybackDecision, calls};
use std::collections::HashMap;

use laravel::auth::RequestGuard;
use laravel::http::NoContent;
use laravel::cache;
use laravel::config::Section;
use crate::openapi::UseApi;
use crate::prelude::*;
use laravel::validation::ValidRequest;
use serde::Serialize;

use crate::config::transcoding::Transcoding;
use crate::hls;
use crate::hls::job;
use crate::hls::network;
use crate::jellyfin::api::dashboard::{PlayState, QueueItem};
use crate::jellyfin::api::static_stream;
use crate::jellyfin::api::remote::{self, Playing};
use crate::jellyfin::auth;
use crate::jellyfin::client;
use crate::jellyfin::device_profile::DeviceProfile;
use crate::jellyfin::media;
use crate::jellyfin::stream_decision::{self, Choice, Method};
use crate::jellyfin::{resources, strings};
use crate::jobs::task_work;
use crate::models::UserConfiguration;
use crate::models::{Activity, Channel, Event, Item, Playback, Resume, User, UserItem};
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
    #[serde(default)]
    failed: bool,
}

impl Report {
    /// The `PlayerStateInfo` a session shows, from the report's fields (request input cannot flatten).
    fn state(&self) -> PlayState {
        let default = PlayState::default();
        let mut state = PlayState {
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
        };
        valid_method(&mut state, self.play_session_id.as_deref());
        state
    }
}

/// Jellyfin's ValidatePlayMethod: a transcode without a running job of the play session plays direct.
pub(crate) fn valid_method(state: &mut PlayState, play_session: Option<&str>) {
    if state.play_method.as_deref() == Some("Transcode") && !play_session.is_some_and(job::active) {
        state.play_method = Some("DirectPlay".to_owned());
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
    #[serde(rename = "static")]
    is_static: Option<bool>,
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

/// Clients that request the static stream without credentials: the app asks `/Videos/{id}/stream` with no auth, which
/// Jellyfin answers anonymously (a known hole, kept closed here). Their PlaybackInfo is answered as if they had disabled
/// direct play, the retry they make after that 401; their HLS URL carries the ApiKey.
const ANONYMOUS_STATIC_CLIENTS: &[&str] = &["Jellyfin for Android TV"];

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
    let (mut body, request) = input.into_parts();
    let play_session_id = laravel::str::random(32);
    // As Jellyfin's MediaInfoHelper: no sources, and NotAllowed, for a user without playback.
    if !user.policy.as_ref().is_none_or(|p| p.enable_media_playback) {
        return Ok(Json(PlaybackInfo { media_sources: Vec::new(), play_session_id, error_code: Some("NotAllowed") }));
    }
    let legacy = crate::jellyfin::api::dashboard::legacy_authorization().await?;
    let device = auth::auth_header(&request, legacy).and_then(|h| auth::field(h, "deviceid"));
    let client = auth::auth_header(&request, legacy).and_then(|h| auth::field(h, "client"));
    if client.as_deref().is_some_and(|c| ANONYMOUS_STATIC_CLIENTS.contains(&c)) {
        body.enable_direct_play = Some(false);
    }
    // shortcut: a `redirect` decision plays as `allow`, until an extension needs to serve the stream from elsewhere.
    if let PlaybackDecision::Deny(reason) = calls::playback_start(item.id, user.id, device.clone()).await {
        tracing::info!(user = %user.id, item = %item.id, "playback refused: {reason}");
        return Ok(Json(PlaybackInfo { media_sources: Vec::new(), play_session_id, error_code: Some("RateLimitExceeded") }));
    }
    let token = auth::token(&request, legacy).unwrap_or_default();
    let device_id = device.unwrap_or_default();
    let config = user.configuration.as_ref().map(|c| c.value().clone()).unwrap_or_default();
    let culture = resources::culture(&request).await?;
    let asked = choice.media_source_id.clone().or_else(|| body.media_source_id.clone());
    // Jellyfin: the body's DeviceProfile, else the one the device registered with its capabilities.
    // The cap and the stored profile are the signed-in device's; the id this request goes by may be another (`network::alias`).
    if let Ok(signed_in) = auth::device(&request).await {
        network::alias(&device_id, &signed_in.device_id);
    }
    let registered: Option<super::dashboard::Capabilities> = laravel::cache::get(&remote::key(auth::session(&request).await?.id, "capabilities")).await?;
    let registered = registered.and_then(|c| c.device_profile).and_then(|p| serde_json::from_value::<DeviceProfile>(p).ok());
    // A profile this PlaybackInfo carries is kept for the device (`client`), refreshing it; the decision reads it as before.
    if let (Some(carried), false) = (&body.device_profile, device_id.is_empty()) {
        client::store(&device_id, carried).await?;
    }
    let profile = body.device_profile.clone().or(registered);
    if let Some(profile) = &profile {
        tracing::info!(device = %device_id, capabilities = %crate::jellyfin::device_profile::capabilities(profile), "client capabilities");
    }
    // A device whose playback stalled gets the bitrate its link carried (`network`): the file plays as stored only if it fits.
    let asked_max = body.max_streaming_bitrate.or(choice.max_streaming_bitrate).or(profile.as_ref().and_then(|p| p.max_streaming_bitrate));
    // The cap is the signed-in device's; the id this request goes by may be another (`network::alias`).
    if let Ok(signed_in) = auth::device(&request).await {
        network::alias(&device_id, &signed_in.device_id);
    }
    if network::cap(&device_id).is_some() {
        body.max_streaming_bitrate = network::capped(&device_id, asked_max);
    }
    // A cached link estimate at or above the file's rate plays it as stored even with a small margin (`network::direct_max`);
    // with no estimate it starts as stored; a stall restarts it transcoded at its cap (`network::started`).
    let link = if !device_id.is_empty() && item.media_type() == "Video" { network::direct_max(&device_id).await } else { None };
    if let Some(direct) = link {
        body.max_streaming_bitrate = Some(body.max_streaming_bitrate.or(asked_max).map_or(direct, |m| m.min(direct)));
    }
    // The link cap as the versions start from it: each version may lower it by its own peak (`direct_cap`).
    let base_max = body.max_streaming_bitrate;
    tracing::info!(device = %device_id, item = %item.id, asked = ?asked_max, max = ?body.max_streaming_bitrate, "playback info");
    let mut sources = Vec::new();
    // The max and the peak (30 s) the first source was decided with: what the stream runs at, and what a stall is measured against.
    let mut first: Option<(Option<i64>, Option<i64>)> = None;
    // The user's data and the parent are the same for every version: asked once.
    let tracks = crate::jellyfin::tracks::Context::of(&item, &user).await?;
    for version in super::versions::of(&item).await? {
        if asked.as_deref().and_then(resources::parse_id).is_none_or(|a| a == version.id) {
            let mut source = resources::media_source(&version, &culture);
            source.path = user.is_admin.then(|| resources::server_path(&version)).flatten();
            tracks.apply(&item, &config, std::slice::from_mut(&mut source));
            // The file's peak over 30 s, read from its index (cached on the media); a video of a device only.
            let p30 = if !device_id.is_empty() && item.media_type() == "Video" { crate::scan::peaks::peaks_cached(&version).await.map(|p| p.p30) } else { None };
            body.max_streaming_bitrate = base_max;
            if let (Some(link), Some(avg)) = (link, source.bitrate) {
                tracing::info!(device = %device_id, link, avg, p30 = ?p30, direct = ?p30.map(|p| link >= p), "direct play check");
                if let Some(cap) = direct_cap(link, avg, p30) {
                    body.max_streaming_bitrate = Some(body.max_streaming_bitrate.map_or(cap, |m| m.min(cap)));
                }
            }
            if first.is_none() {
                first = Some((body.max_streaming_bitrate.or(asked_max), p30));
            }
            let ids = Ids { item: item.id, play_session_id: &play_session_id, device_id: &device_id, token: &token };
            let source = match &profile {
                Some(profile) if item.media_type() != "Audio" => decided(source, profile, &choice, &body, &config, &ids, asked.as_deref(), asked_max),
                Some(_) => source_for(source, &version, &choice, &body, &play_session_id, &token),
                // As Jellyfin: without a DeviceProfile the stored source is returned untouched.
                None => resources::MediaSourceJson { required_http_headers: Some(HashMap::new()), formats: Some(Vec::new()), ..source },
            };
            sources.push(permitted(source, &user, item.media_type() == "Audio"));
        }
    }
    if let (Some(source), Some((max, p30))) = (sources.first(), first) {
        network::started(&device_id, source.bitrate.map(|b| max.map_or(b, |m| b.min(m))), p30.or(source.bitrate), source.transcoding_url.is_none());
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

/// The max a file plays as stored under, when the device's link (`link`, bit/s) carries the file's peak over 30 s (`p30`)
/// but not the file's average (`avg`): the average scaled down by the link's share of the peak, which the average-based
/// decision transcodes. None when the peak is unknown or the link carries it, so the link cap stays as it is.
fn direct_cap(link: i64, avg: i64, p30: Option<i64>) -> Option<i64> {
    let p30 = p30.filter(|&p| p > 0)?;
    (link < p30).then(|| (i128::from(link) * i128::from(avg) / i128::from(p30)) as i64)
}

/// A video source decided against the client's `DeviceProfile`, as Jellyfin's `SetDeviceSpecificData`.
// `asked_max` is the device's own max, before a stall cap lowered the body's: the audio is sized to it.
#[allow(clippy::too_many_arguments)]
fn decided(mut source: resources::MediaSourceJson, profile: &DeviceProfile, choice: &StreamChoice, body: &PlaybackInfoBody, config: &UserConfiguration, ids: &Ids, asked: Option<&str>, asked_max: Option<i64>) -> resources::MediaSourceJson {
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
        asked_bitrate: asked_max,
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
        // The ABR's ceiling is the client's own ask, not the cap sent back; the URL carries it so that a restart keeps it.
        if let Some(max) = asked_max.filter(|max| *max > 0) {
            url.push_str(&format!("&ClientMaxBitrate={max}"));
        }
        for (off, extra) in [(!video_copy, "&allowVideoStreamCopy=false"), (!audio_copy, "&allowAudioStreamCopy=false"), (plan.always_burn, "&alwaysBurnInSubtitleWhenTranscoding=true")] {
            if off {
                url.push_str(extra);
            }
        }
        source.transcoding_url = Some(url);
    }
    tracing::info!(
        item = %ids.item,
        source = %source.id,
        transcode = plan.method == Method::Transcode,
        reasons = %crate::jellyfin::device_profile::reason_names(plan.reasons).join(","),
        "media source decision"
    );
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
pub(crate) fn direct_playable(profile: Option<&DeviceProfile>, item: &Item) -> bool {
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
pub(crate) async fn shaped(request: &Request, user: &User, mut output: hls::Output) -> laravel::Result<hls::Output> {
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
pub async fn playlist(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(output): Query<hls::Output>, Query(source): Query<MasterSource>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Playlist>> {
    let item = crate::jellyfin::access::playable(&user, resources::parse_id(&id).or_abort(404)?).await?;
    let output = shaped(&request, &user, output).await?;
    let query = client_query(&request);
    let master = request.uri().path().to_ascii_lowercase().ends_with("/master.m3u8");
    tracing::info!(item = %id, device = ?output.device_id, play_session = ?output.play_session_id, master, "hls playlist requested");
    if master {
        // Jellyfin's DynamicHlsController takes the media version as required on the master playlist only.
        source.media_source_id.or_abort(400)?;
        let token = crate::jellyfin::auth::token(&request, false).unwrap_or_default();
        let body = hls::master_playlist(&item, &output, &query, &token, &resources::culture(&request).await?, !crate::jellyfin::access::local(request.ip()).await?).await?;
        return Ok(body.with_header("content-type", "application/vnd.apple.mpegurl").into());
    }
    Ok(hls::playlist(&transcoding.ffprobe, &item, &output, |n, ext, ticks| format!("hls1/main/{n}.{ext}?{query}{ticks}")).await?.with_header("content-type", "application/vnd.apple.mpegurl").into())
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MasterSource {
    media_source_id: Option<String>,
}

/// `GET /videos/{id}/hls/{playlist}/stream.m3u8`: the older layout, segments beside the playlist.
pub async fn legacy_playlist(Authenticated(user): Authenticated<User>, Params((id, _)): Params<(String, String)>, Query(output): Query<hls::Output>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Playlist>> {
    let item = crate::jellyfin::access::playable(&user, resources::parse_id(&id).or_abort(404)?).await?;
    let output = shaped(&request, &user, output).await?;
    tracing::info!(item = %id, device = ?output.device_id, play_session = ?output.play_session_id, master = false, "hls playlist requested");
    let query = client_query(&request);
    Ok(hls::playlist(&transcoding.ffprobe, &item, &output, |n, ext, _| format!("{n}.{ext}?{query}")).await?.with_header("content-type", "application/vnd.apple.mpegurl").into())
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

/// `DELETE /videos/active_encodings`: stops the transcoded runs of the play session, else of the device. Jellyfin
/// requires both queries to be non-empty.
pub async fn stop_encoding(Query(query): Query<StopQuery>) -> laravel::Result<NoContent> {
    let device = query.device_id.filter(|d| !d.is_empty()).or_abort(400)?;
    let session = query.play_session_id.filter(|s| !s.is_empty()).or_abort(400)?;
    job::stop(&job::Owner { device: Some(device), session: Some(session) }).await;
    Ok(NoContent)
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StopQuery {
    device_id: Option<String>,
    play_session_id: Option<String>,
}

/// `GET /videos/{id}/live.m3u8`: a film's event playlist, whose segments are the legacy `hls/{id}/` URLs; a channel goes to `live_tv::playlist`.
pub async fn live(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(output): Query<hls::Output>, Query(source): Query<MasterSource>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Playlist>> {
    let item_id = resources::parse_id(&id).or_abort(404)?;
    if Channel::find(item_id).await?.is_some() {
        return crate::jellyfin::api::live_tv::playlist(Authenticated(user), Params(id), Query(output), Query(source), transcoding, request).await;
    }
    let item = crate::jellyfin::access::playable(&user, item_id).await?;
    let output = shaped(&request, &user, output).await?;
    tracing::info!(item = %id, device = ?output.device_id, play_session = ?output.play_session_id, master = false, "hls playlist requested");
    let legacy = legacy_id(&item_id.simple().to_string(), &user.id.simple().to_string(), output.play_session_id.as_deref().unwrap_or_default())?;
    let query = format!("{}&UserId={}", client_query(&request), user.id.simple());
    let body = hls::playlist(&transcoding.ffprobe, &item, &output, |n, ext, _| format!("hls/{legacy}/{n}.{ext}?{query}")).await?;
    // As Jellyfin's WaitForMinimumSegmentCount, the answer waits until the first segments are made; like it, no limit but the request's.
    for n in 0..output.min_segments.unwrap_or_default().min(body.matches("#EXTINF:").count() as i64) {
        hls::segment(&transcoding, &item, n, &output, &mut hls::timing::Timing::start(n)).await?;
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
pub async fn legacy_segment(Params((id, playlist, segment)): Params<(String, String, String)>, Query(output): Query<hls::Output>, Query(owner): Query<LegacyOwner>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Video>> {
    let requested = std::time::Instant::now();
    if playlist == "live" {
        let user = crate::jellyfin::auth::DeviceTokens.user(&request).await?.ok_or_else(|| laravel::abort(401))?;
        return crate::jellyfin::api::live_tv::segment(Authenticated(user), Params((id, playlist, segment)), Query(output), transcoding, request).await;
    }
    let item_id = resources::parse_id(&id).or_abort(404)?;
    let owner_id = resources::parse_id(owner.user_id.as_deref().unwrap_or_default()).or_abort(404)?;
    let parts = [item_id.simple().to_string(), owner_id.simple().to_string(), output.play_session_id.clone().unwrap_or_default()];
    if !laravel_core::crypt::hmac::verify(legacy_key()?.as_bytes(), &parts, &playlist) {
        return Err(laravel::abort(404));
    }
    let user = User::find(owner_id).await?.or_abort(404)?;
    let n = segment_number(&segment)?;
    let mut timing = hls::timing::Timing::start(n);
    let item = crate::jellyfin::access::playable(&user, item_id).await?;
    timing.mark("playable");
    let output = shaped(&request, &user, output).await?;
    timing.mark("shaped");
    let (bytes, mime) = hls::segment(&transcoding, &item, n, &output, &mut timing).await?;
    Ok(hls::segment_response(bytes, mime, n, &output, requested).into())
}

/// `GET /videos/{id}/hls1/{playlist}/{n}.ts|.mp4`; -1.mp4 is the fMP4 header.
pub async fn segment(Authenticated(user): Authenticated<User>, Params((id, _, segment)): Params<(String, String, String)>, Query(output): Query<hls::Output>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Video>> {
    let requested = std::time::Instant::now();
    let n = segment_number(&segment)?;
    let mut timing = hls::timing::Timing::start(n);
    if output.start_time_ticks.is_some_and(|t| t > 0) {
        return Err(laravel::abort(400));
    }
    let item = crate::jellyfin::access::playable(&user, resources::parse_id(&id).or_abort(404)?).await?;
    timing.mark("playable");
    let output = shaped(&request, &user, output).await?;
    timing.mark("shaped");
    let (bytes, mime) = hls::segment(&transcoding, &item, n, &output, &mut timing).await?;
    Ok(hls::segment_response(bytes, mime, n, &output, requested).into())
}

fn segment_number(segment: &str) -> laravel::Result<i64> {
    segment.split_once('.').and_then(|(n, _)| n.parse().ok()).or_abort(404)
}

/// `GET /videos/{id}/stream[.{container}]`: the file as stored when `Static` asks for it, else a progressive transcode.
pub async fn stream(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(choice): Query<StreamChoice>, Query(output): Query<hls::Output>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Video>> {
    video_stream(&user, &id, &choice, output, &transcoding, None, &request).await.map(Into::into)
}

/// `GET /videos/{id}/stream.{container}`: the container in the path is the transcode's container.
pub async fn stream_as(Authenticated(user): Authenticated<User>, Params((id, container)): Params<(String, String)>, Query(choice): Query<StreamChoice>, Query(output): Query<hls::Output>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Video>> {
    video_stream(&user, &id, &choice, output, &transcoding, Some(&container), &request).await.map(Into::into)
}

/// The version's file for `Static`, else its progressive transcode, as Jellyfin's `GetVideoStream` answers.
async fn video_stream(user: &User, id: &str, choice: &StreamChoice, output: hls::Output, transcoding: &Transcoding, container: Option<&str>, request: &Request) -> laravel::Result<Response> {
    let item = crate::jellyfin::access::playable(user, resources::parse_id(id).or_abort(404)?).await?;
    let version = super::versions::pick(item, choice.media_source_id.as_deref()).await?;
    if choice.is_static.unwrap_or_default() {
        if static_gone(output.play_session_id.as_deref()) {
            return Err(laravel::abort(410));
        }
        let Some(session) = output.play_session_id.clone() else {
            return version.stream();
        };
        // A play session's direct stream ends early once the session ends (see `static_stream`).
        let range = static_stream::requested_range(request.method(), request.headers());
        return static_stream::serve(&version.local_path()?, version.file_content_type(), range, session).await;
    }
    let mime = match container {
        Some("mp4" | "m4v") => "video/mp4",
        Some("ts") => "video/mp2t",
        _ => "video/x-matroska",
    };
    if !laravel::storage::disk("media")?.exists(version.path.as_deref().or_abort(404)?).await? {
        return Err(laravel::abort(404));
    }
    let streamed = hls::progressive(transcoding, &version, &output, container.unwrap_or("mkv")).await?;
    Ok(streamed.content_type(mime).into_response())
}

/// Whether a static (direct) stream of this play session must not start: its stream was ended at a stall (`network::end`),
/// and the player is to ask PlaybackInfo again. A request without a play session is never gone.
pub(crate) fn static_gone(play_session: Option<&str>) -> bool {
    play_session.is_some_and(network::ended)
}

/// `POST /sessions/playing`: the item started.
pub async fn start(Authenticated(user): Authenticated<User>, input: ValidRequest<Report>) -> laravel::Result<NoContent> {
    let (report, request) = input.into_parts();
    let item = save(&user, &report, Event::Start).await?;
    for other in super::userdata::session_users(&request).await? {
        UserItem::record(other, &item, Playback { position_ms: None, audio_stream_index: None, subtitle_stream_index: None, event: Event::Start, resume: resume().await? }).await?;
    }
    calls::dispatch(EventKind::PlaybackStart, Some(user.id), Some(item.id), report.position_ticks);
    calls::dispatch(EventKind::UserDataSaved, Some(user.id), Some(item.id), "PlaybackStart");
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
    if let Ok(device) = auth::device(&request).await {
        let behind = report.play_session_id.as_deref().is_some_and(job::encoding_behind);
        let verdict = network::report(&device.device_id, report.position_ticks, report.is_paused, behind);
        if verdict.is_some_and(|v| v.restart) {
            if let Some(session) = &report.play_session_id {
                network::end(session);
            }
            let sent = remote::restart(device.id, user.id, item.id.simple().to_string(), report.position_ticks, report.media_source_id.clone(), report.audio_stream_index, report.subtitle_stream_index);
            tracing::warn!(device = %device.device_id, sent, "stream restarted at its cap");
        } else if network::back_to_direct(&device.device_id) {
            if let Some(session) = &report.play_session_id {
                network::end(session);
            }
            let sent = remote::restart(device.id, user.id, item.id.simple().to_string(), report.position_ticks, report.media_source_id.clone(), report.audio_stream_index, report.subtitle_stream_index);
            tracing::warn!(device = %device.device_id, sent, "stream restarted as stored");
        }
    }
    calls::dispatch(EventKind::PlaybackProgress, Some(user.id), Some(item.id), report.position_ticks);
    calls::dispatch(EventKind::UserDataSaved, Some(user.id), Some(item.id), "PlaybackProgress");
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
    calls::dispatch(EventKind::UserDataSaved, Some(user.id), Some(item.id), "PlaybackFinished");
    if let Ok(device) = auth::device(input.request()).await {
        network::stopped(&device.device_id);
    }
    forget_playing(input.request()).await?;
    log(&user, &item, input.request(), true).await?;
    Ok(NoContent)
}

/// Keeps what the caller's session plays for `/Sessions`; Jellyfin stops a playback silent for 5 minutes.
pub(crate) async fn playing(request: &Request, item: &Item, state: PlayState) -> laravel::Result<()> {
    store_playing(request, item, state, Vec::new(), None).await
}

/// The seconds a paused playback still counts as watched, for the scheduled tasks.
const PAUSE_WATCHED: i64 = 15 * 60;

/// As `playing`, with the queue and the PlaylistItemId the report carried.
pub(crate) async fn store_playing(request: &Request, item: &Item, state: PlayState, queue: Vec<QueueItem>, playlist_item_id: Option<String>) -> laravel::Result<()> {
    let session = auth::session(request).await?.id;
    let at = laravel::now().timestamp();
    let before: Option<Playing> = if state.is_paused { cache::get(&remote::key(session, "playing")).await? } else { None };
    let paused_at = state.is_paused.then(|| before.and_then(|b| b.paused_at).unwrap_or(at.as_second()));
    let now = Playing { item: item.id, state, checked_in: at.to_string(), queue, playlist_item_id, paused_at };
    cache::put(&remote::key(session, "playing"), now, 5.minutes()).await?;
    // A pause left behind keeps reporting: past a while, nobody watches.
    if paused_at.is_none_or(|since| at.as_second() - since < PAUSE_WATCHED) {
        task_work::note_playback().await?;
    }
    Ok(())
}

/// The caller's session plays nothing anymore.
pub(crate) async fn forget_playing(request: &Request) -> laravel::Result<()> {
    cache::forget(&remote::key(auth::session(request).await?.id, "playing")).await?;
    Ok(())
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PingQuery {
    pub play_session_id: String,
}

/// `POST /sessions/playing/ping`: keeps the transcoded runs of the play session alive.
pub async fn ping(Query(query): Query<PingQuery>) -> NoContent {
    job::touch(&query.play_session_id);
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
    if matches!(event, Event::Progress | Event::Stop) && report.position_ticks.is_some_and(|t| t < 0) {
        return Err(laravel::abort(400));
    }
    // Jellyfin's OnPlaybackStopped: a failed playback saves nothing.
    if matches!(event, Event::Stop) && report.failed {
        return Ok(item);
    }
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

/// As Jellyfin's FilterEvents: cues that ended before the start are dropped, the others move back by it
/// unless `copy` keeps the timestamps, and cues starting after a positive `end` are dropped.
fn cut_events(events: Vec<TrackEvent>, start: i64, end: i64, copy: bool) -> Vec<TrackEvent> {
    events.into_iter().filter_map(|e| {
        let (start_position_ticks, end_position_ticks) = cut_span((e.start_position_ticks, e.end_position_ticks), start, end, copy)?;
        Some(TrackEvent { start_position_ticks, end_position_ticks, ..e })
    }).collect()
}

/// The times of one cue cut as `cut_events` does; `None` when it is dropped.
fn cut_span((from, to): (i64, i64), start: i64, end: i64, copy: bool) -> Option<(i64, i64)> {
    if from < start && to < start || end > 0 && from > end {
        return None;
    }
    Some(if copy { (from, to) } else { ((from - start).max(0), (to - start).max(0)) })
}

/// The cues of an SRT, WebVTT or ASS track cut as `cut_events` does, written back in the same format.
fn cut_text(text: &[u8], format: &str, start: i64, end: i64, copy: bool) -> Vec<u8> {
    if matches!(format, "ass" | "ssa") {
        return cut_ass(text, start, end, copy);
    }
    let stamp = |ticks: i64, sep: char| format!("{:02}:{:02}:{:02}{sep}{:03}", ticks / 36_000_000_000, ticks / 600_000_000 % 60, ticks / 10_000_000 % 60, ticks / 10_000 % 1000);
    let sep = if format == "vtt" { '.' } else { ',' };
    let mut out = String::from(if format == "vtt" { "WEBVTT\n\n" } else { "" });
    for (n, e) in cut_events(track_events(&String::from_utf8_lossy(text)), start, end, copy).iter().enumerate() {
        if format == "srt" {
            out += &format!("{}\n", n + 1);
        }
        out += &format!("{} --> {}\n{}\n\n", stamp(e.start_position_ticks, sep), stamp(e.end_position_ticks, sep), e.text);
    }
    out.into_bytes()
}

/// The `Dialogue:` lines of an ASS track cut as `cut_events` does; the header and the styles stay.
/// shortcut: a Dialogue line with a bad time is kept as it is, until the subtitle reader parses ASS.
fn cut_ass(text: &[u8], start: i64, end: i64, copy: bool) -> Vec<u8> {
    let mut out = String::new();
    for line in String::from_utf8_lossy(text).lines() {
        let Some(dialogue) = line.strip_prefix("Dialogue:") else {
            out += line;
            out.push('\n');
            continue;
        };
        let mut parts: Vec<String> = dialogue.splitn(10, ',').map(str::to_owned).collect();
        let times = parts.get(1).zip(parts.get(2)).and_then(|(s, e)| Some((ass_ticks(s)?, ass_ticks(e)?)));
        let Some(times) = times else {
            out += line;
            out.push('\n');
            continue;
        };
        let Some((s, e)) = cut_span(times, start, end, copy) else { continue };
        parts[1] = ass_stamp(s);
        parts[2] = ass_stamp(e);
        out += &format!("Dialogue:{}\n", parts.join(","));
    }
    out.into_bytes()
}

/// An ASS time `h:mm:ss.cc` in ticks.
fn ass_ticks(time: &str) -> Option<i64> {
    let (hms, cs) = time.trim().split_once('.')?;
    let &[h, m, s] = hms.split(':').map(str::parse::<i64>).collect::<Result<Vec<_>, _>>().ok()?.as_slice() else { return None };
    Some(((h * 3600 + m * 60 + s) * 100 + cs.parse::<i64>().ok()?) * 100_000)
}

fn ass_stamp(ticks: i64) -> String {
    let c = ticks / 100_000;
    format!("{}:{:02}:{:02}.{:02}", c / 360_000, c / 6_000 % 60, c / 100 % 60, c % 100)
}

/// As Jellyfin's `GetVttTimestampMap`: the MPEG-TS clock of the segment, announced in the WebVTT header.
fn vtt_time_map(vtt: Vec<u8>, mpegts: i64) -> Vec<u8> {
    let header = format!("WEBVTT\nX-TIMESTAMP-MAP=MPEGTS:{mpegts},LOCAL:00:00:00.000");
    String::from_utf8_lossy(&vtt).replacen("WEBVTT", &header, 1).into_bytes()
}

/// `00:00:02,000` as ticks of 100 ns: 20000000.
fn ticks(time: &str) -> Option<i64> {
    let (hms, ms) = time.trim().split_once([',', '.'])?;
    let [h, m, s]: [i64; 3] = hms.split(':').map(|p| p.parse().ok()).collect::<Option<Vec<_>>>()?.try_into().ok()?;
    Some(((h * 3600 + m * 60 + s) * 1000 + ms.parse::<i64>().ok()?) * 10_000)
}

/// The query of a subtitle stream, as Jellyfin's `GetSubtitle` reads it.
#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SubtitleCut {
    end_position_ticks: Option<i64>,
    #[serde(default)]
    copy_timestamps: bool,
    #[serde(default)]
    add_vtt_time_map: bool,
    vtt_timestamp_map_mpegts: Option<i64>,
}

/// `GET /videos/{id}/{source}/subtitles/{index}/stream.{format}`: a text track converted by ffmpeg.
pub async fn subtitles(Authenticated(user): Authenticated<User>, Params((id, _, index, file)): Params<(String, String, u32, String)>, Query(cut): Query<SubtitleCut>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Text>> {
    track(user, id, index, file, 0, cut, transcoding).await
}

/// The same route with the start position in ticks: the cues are cut to it as Jellyfin's `FilterEvents` does.
pub async fn subtitles_from(Authenticated(user): Authenticated<User>, Params((id, _, index, start, file)): Params<(String, String, u32, i64, String)>, Query(cut): Query<SubtitleCut>, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Text>> {
    track(user, id, index, file, start, cut, transcoding).await
}

async fn track(user: User, id: String, index: u32, file: String, start: i64, cut: SubtitleCut, transcoding: Section<Transcoding>) -> laravel::Result<UseApi<Response, media::Text>> {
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
    let mut bytes = hls::subtitles(&transcoding.ffmpeg, &path, item.id, index, &texts, format).await?;
    let end = cut.end_position_ticks.unwrap_or(0);
    // shortcut: the other formats (PGS, ...) keep the whole track, until they are parsed as text.
    if !js && matches!(format, "srt" | "vtt" | "ass" | "ssa") && (start > 0 || end > 0) {
        bytes = cut_text(&bytes, format, start, end, cut.copy_timestamps);
    }
    if format == "vtt" && cut.add_vtt_time_map {
        bytes = vtt_time_map(bytes, cut.vtt_timestamp_map_mpegts.unwrap_or(900_000));
    }
    if js {
        let events = cut_events(track_events(&String::from_utf8_lossy(&bytes)), start, end, cut.copy_timestamps);
        return Ok(Json(TrackEvents { track_events: events }).into_response().with_header("content-type", mime).into());
    }
    Ok(bytes.with_header("content-type", mime).into())
}

#[cfg(test)]
mod tests {
    use super::{direct_cap, network, static_gone, track_events};

    #[test]
    fn a_link_short_of_the_peak_lowers_the_max_below_the_average() {
        // 8 Mbit/s link, 5 Mbit/s average, 9.6 Mbit/s peak over 30 s: 8 * 5 / 9.6 = 4.17 Mbit/s, under the average.
        let cap = direct_cap(8_000_000, 5_000_000, Some(9_600_000));
        assert_eq!(cap, Some(4_166_666));
        assert!(cap.is_some_and(|c| c < 5_000_000));
    }

    #[test]
    fn a_link_that_carries_the_peak_leaves_the_max() {
        assert_eq!(direct_cap(10_000_000, 5_000_000, Some(9_600_000)), None);
        assert_eq!(direct_cap(9_600_000, 5_000_000, Some(9_600_000)), None);
    }

    #[test]
    fn an_unknown_peak_leaves_the_max() {
        assert_eq!(direct_cap(8_000_000, 5_000_000, None), None);
    }

    #[test]
    fn an_ended_play_session_is_gone_for_a_static_stream() {
        assert!(!static_gone(None));
        assert!(!static_gone(Some("static-gone-live")));
        network::end("static-gone-ended");
        assert!(static_gone(Some("static-gone-ended")));
        assert!(!static_gone(Some("static-gone-live")));
    }

    #[test]
    fn srt_cues_become_numbered_track_events_in_ticks() {
        let events = track_events("\u{feff}1\r\n00:00:02,000 --> 00:00:06,000\r\nBonjour\r\nLa suite\r\n\r\n2\n00:01:00,500 --> 00:01:01,000 X1:0\nSalut\n");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].id, "1");
        assert_eq!((events[0].start_position_ticks, events[0].end_position_ticks), (20_000_000, 60_000_000));
        assert_eq!(events[0].text, "Bonjour\nLa suite");
        assert_eq!((events[1].id.as_str(), events[1].start_position_ticks), ("2", 605_000_000));
    }

    #[test]
    fn cues_before_the_start_are_dropped_and_the_others_move_back() {
        let srt = "1\n00:00:02,000 --> 00:00:06,000\nBonjour\n\n2\n00:01:00,500 --> 00:01:01,000\nSalut\n";
        let events = super::cut_events(track_events(srt), 30_000_000, 0, false);
        assert_eq!(events.len(), 2);
        assert_eq!((events[0].start_position_ticks, events[0].end_position_ticks), (0, 30_000_000));
        assert_eq!(events[1].start_position_ticks, 575_000_000);
        assert!(super::cut_events(track_events(srt), 615_000_000, 0, false).is_empty());
    }

    #[test]
    fn an_end_drops_later_cues_and_copied_timestamps_stay() {
        let srt = "1\n00:00:02,000 --> 00:00:06,000\nBonjour\n\n2\n00:01:00,500 --> 00:01:01,000\nSalut\n";
        let events = super::cut_events(track_events(srt), 0, 300_000_000, false);
        assert_eq!(events.len(), 1);
        let events = super::cut_events(track_events(srt), 300_000_000, 0, true);
        assert_eq!((events.len(), events[0].start_position_ticks), (1, 605_000_000));
    }

    #[test]
    fn a_cut_srt_or_vtt_track_is_written_back_in_its_format() {
        let srt = b"1\n00:00:02,000 --> 00:00:06,000\nBonjour\n\n2\n00:01:00,500 --> 00:01:01,000\nSalut\n";
        assert_eq!(String::from_utf8(super::cut_text(srt, "srt", 300_000_000, 0, false)).unwrap(), "1\n00:00:30,500 --> 00:00:31,000\nSalut\n\n");
        assert_eq!(String::from_utf8(super::cut_text(srt, "vtt", 300_000_000, 0, false)).unwrap(), "WEBVTT\n\n00:00:30.500 --> 00:00:31.000\nSalut\n\n");
    }

    #[test]
    fn a_cut_ass_track_keeps_its_header_and_moves_its_dialogues() {
        let ass = b"[Script Info]\nTitle: x\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:02.00,0:00:06.00,Default,,0,0,0,,Bonjour, toi\nDialogue: 0,0:01:00.50,0:01:01.00,Default,,0,0,0,,Salut\n";
        let cut = String::from_utf8(super::cut_text(ass, "ass", 300_000_000, 0, false)).unwrap();
        assert_eq!(cut, "[Script Info]\nTitle: x\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:30.50,0:00:31.00,Default,,0,0,0,,Salut\n");
    }

    #[test]
    fn the_time_map_goes_under_the_webvtt_header() {
        let map = super::vtt_time_map(b"WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHi\n".to_vec(), 900_000);
        assert!(String::from_utf8(map).unwrap().starts_with("WEBVTT\nX-TIMESTAMP-MAP=MPEGTS:900000,LOCAL:00:00:00.000\n\n"));
    }
}
