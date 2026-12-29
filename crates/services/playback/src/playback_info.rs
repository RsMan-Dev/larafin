//! `PlaybackInfo`: the media source a client starts from, as the file stored or as an HLS transcode its device profile asks for.

use std::collections::HashMap;

use laravel::prelude::*;
use laravel::validation::ValidRequest;
use serde::Serialize;

use larafin_db::{Item, User, UserConfiguration};
use larafin_extensions::PlaybackDecision;
use larafin_json::Json;
use larafin_link::Links;
use larafin_stream_decision::{Choice, DeviceProfile, Method};

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct StreamChoice {
    pub audio_stream_index: Option<u32>,
    pub subtitle_stream_index: Option<u32>,
    pub media_source_id: Option<String>,
    pub enable_direct_play: Option<bool>,
    pub enable_direct_stream: Option<bool>,
    pub enable_transcoding: Option<bool>,
    pub max_streaming_bitrate: Option<i64>,
    #[serde(rename = "static")]
    pub is_static: Option<bool>,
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
    media_sources: Vec<larafin_media_source::MediaSourceJson>,
    play_session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    error_code: Option<&'static str>,
}

/// `info` for the item already looked up (`None`: not found or not visible).
pub async fn info_for(links: &Links, item: Option<Item>, user: User, choice: StreamChoice, input: ValidRequest<PlaybackInfoBody>) -> laravel::Result<Json<PlaybackInfo>> {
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
    let legacy = laravel::resolve::<larafin_preferences::Preferences>().await?.legacy_authorization().await?;
    let device = larafin_accounts::auth_header(&request, legacy).and_then(|h| larafin_accounts::field(h, "deviceid"));
    let client = larafin_accounts::auth_header(&request, legacy).and_then(|h| larafin_accounts::field(h, "client"));
    if client.as_deref().is_some_and(|c| ANONYMOUS_STATIC_CLIENTS.contains(&c)) {
        body.enable_direct_play = Some(false);
    }
    // shortcut: a `redirect` decision plays as `allow`, until an extension needs to serve the stream from elsewhere.
    if let PlaybackDecision::Deny(reason) = larafin_extensions::playback_start(item.id, user.id, device.clone()).await {
        tracing::info!(user = %user.id, item = %item.id, "playback refused: {reason}");
        return Ok(Json(PlaybackInfo { media_sources: Vec::new(), play_session_id, error_code: Some("RateLimitExceeded") }));
    }
    let token = larafin_accounts::token(&request, legacy).unwrap_or_default();
    let device_id = device.unwrap_or_default();
    let config = user.configuration.as_ref().map(|c| c.value().clone()).unwrap_or_default();
    let culture = larafin_item_resources::culture(&request).await?;
    let asked = choice.media_source_id.clone().or_else(|| body.media_source_id.clone());
    // Jellyfin: the body's DeviceProfile, else the one the device registered with its capabilities.
    // The cap and the stored profile are the signed-in device's; the id this request goes by may be another (`Links::alias`).
    if let Ok(signed_in) = larafin_accounts::device(&request).await {
        links.alias(&device_id, &signed_in.device_id);
    }
    let registered: Option<larafin_sessions::Capabilities> = laravel::cache::get(&larafin_sessions::key(larafin_accounts::session(&request).await?.id, "capabilities")).await?;
    let registered = registered.and_then(|c| c.device_profile).and_then(|p| serde_json::from_value::<DeviceProfile>(p).ok());
    // A profile this PlaybackInfo carries is kept for the device (`client`), refreshing it; the decision reads it as before.
    if let (Some(carried), false) = (&body.device_profile, device_id.is_empty()) {
        larafin_device_profiles::store(&device_id, carried).await?;
    }
    let profile = body.device_profile.clone().or(registered);
    if let Some(profile) = &profile {
        tracing::info!(device = %device_id, capabilities = %larafin_stream_decision::capabilities(profile), "client capabilities");
    }
    // A device whose playback stalled gets the bitrate its link carried (`Links`): the file plays as stored only if it fits.
    let asked_max = body.max_streaming_bitrate.or(choice.max_streaming_bitrate).or(profile.as_ref().and_then(|p| p.max_streaming_bitrate));
    // The cap is the signed-in device's; the id this request goes by may be another (`Links::alias`).
    if let Ok(signed_in) = larafin_accounts::device(&request).await {
        links.alias(&device_id, &signed_in.device_id);
    }
    if links.cap(&device_id).is_some() {
        body.max_streaming_bitrate = links.capped(&device_id, asked_max);
    }
    // A cached link estimate at or above the file's rate plays it as stored even with a small margin (`Links::direct_max`);
    // with no estimate it starts as stored; a stall restarts it transcoded at its cap (`Links::started`).
    let link = if !device_id.is_empty() && item.media_type() == "Video" { links.direct_max(&device_id).await } else { None };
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
    let tracks = larafin_item_resources::Context::of(&item, &user).await?;
    for version in crate::versions::of(&item).await? {
        if asked.as_deref().and_then(larafin_ids::parse_id).is_none_or(|a| a == version.id) {
            let mut source = larafin_item_resources::media_source(&version, &culture);
            source.path = user.is_admin.then(|| larafin_item_resources::server_path(&version)).flatten();
            tracks.apply(&item, &config, std::slice::from_mut(&mut source));
            // The file's peak over 30 s, read from its index (cached on the media); a video of a device only.
            let p30 = if !device_id.is_empty() && item.media_type() == "Video" { larafin_peaks::peaks_cached(&version).await.map(|p| p.p30) } else { None };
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
                None => larafin_media_source::MediaSourceJson { required_http_headers: Some(HashMap::new()), formats: Some(Vec::new()), ..source },
            };
            sources.push(permitted(source, &user, item.media_type() == "Audio"));
        }
    }
    if let (Some(source), Some((max, p30))) = (sources.first(), first) {
        links.started(&device_id, source.bitrate.map(|b| max.map_or(b, |m| b.min(m))), p30.or(source.bitrate), source.transcoding_url.is_none());
    }
    Ok(Json(PlaybackInfo { media_sources: sources, play_session_id, error_code: None }))
}

/// Jellyfin's MediaInfoHelper: a user without audio transcoding gets no transcode of audio, and a video needs one of
/// video transcoding, audio transcoding or remuxing; without one, nothing but direct play is offered.
fn permitted(mut source: larafin_media_source::MediaSourceJson, user: &User, audio: bool) -> larafin_media_source::MediaSourceJson {
    let p = larafin_db::policy(user);
    if !p.enable_audio_playback_transcoding && (audio || (!p.enable_video_playback_transcoding && !p.enable_playback_remuxing)) {
        source.supports_transcoding = false;
        if !source.supports_direct_stream {
            source.transcoding_url = None;
            source.transcoding_container = None;
        }
    }
    source
}

/// The `Ids` a decided transcode's URL names: the item, its play session, its device and the token.
struct Ids<'a> {
    item: laravel::str::Uuid,
    play_session_id: &'a str,
    device_id: &'a str,
    token: &'a str,
}

/// A video source decided against the client's `DeviceProfile`, as Jellyfin's `SetDeviceSpecificData`.
// `asked_max` is the device's own max, before a stall cap lowered the body's: the audio is sized to it.
#[allow(clippy::too_many_arguments)]
fn decided(mut source: larafin_media_source::MediaSourceJson, profile: &DeviceProfile, choice: &StreamChoice, body: &PlaybackInfoBody, config: &UserConfiguration, ids: &Ids, asked: Option<&str>, asked_max: Option<i64>) -> larafin_media_source::MediaSourceJson {
    source.required_http_headers = Some(HashMap::new());
    source.formats = Some(Vec::new());
    let flag = |value: Option<bool>, query: Option<bool>, default: bool| value.or(query).unwrap_or(default);
    // As Jellyfin: the track indexes apply only to the source they were asked for.
    let this = asked.and_then(larafin_ids::parse_id).is_some_and(|a| larafin_ids::parse_id(&source.id) == Some(a));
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
    let mut plan = larafin_stream_decision::decide(&mut source, &c);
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
        reasons = %larafin_stream_decision::reason_names(plan.reasons).join(","),
        "media source decision"
    );
    let ticks = body.start_time_ticks.unwrap_or(0);
    let snapshot = source.clone();
    for stream in source.media_streams.iter_mut().filter(|s| s.kind == "Subtitle") {
        let sp = larafin_stream_decision::subtitle_profile(&snapshot, stream, &profile.subtitle_profiles, plan.method, plan.container.as_deref(), plan.protocol.as_deref());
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

/// One version's media source, made playable; its HLS URL names the version itself, so segments need no lookup.
fn source_for(mut source: larafin_media_source::MediaSourceJson, item: &Item, choice: &StreamChoice, body: &PlaybackInfoBody, play_session_id: &str, token: &str) -> larafin_media_source::MediaSourceJson {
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

/// The max a file plays as stored under, when the device's link (`link`, bit/s) carries the file's peak over 30 s (`p30`)
/// but not the file's average (`avg`): the average scaled down by the link's share of the peak, which the average-based
/// decision transcodes. None when the peak is unknown or the link carries it, so the link cap stays as it is.
fn direct_cap(link: i64, avg: i64, p30: Option<i64>) -> Option<i64> {
    let p30 = p30.filter(|&p| p > 0)?;
    (link < p30).then(|| (i128::from(link) * i128::from(avg) / i128::from(p30)) as i64)
}

/// Whether a `DirectPlayProfiles` entry of the item's kind lists its container and codecs; without a profile, as a browser.
pub fn direct_playable(profile: Option<&DeviceProfile>, item: &Item) -> bool {
    let Some(profiles) = profile.and_then(|p| p.direct_play_profiles.as_deref()) else { return item.browser_playable() };
    let container = item.media_data().and_then(|m| m.container.as_deref()).unwrap_or("");
    let lists = |list: Option<&str>, value: &str| list.is_none_or(|l| l.is_empty() || value.is_empty() || larafin_media_source::csv(l).iter().any(|v| v.eq_ignore_ascii_case(value)));
    let audio = item.media_type() == "Audio";
    let kind = if audio { "Audio" } else { "Video" };
    profiles.iter().any(|p| {
        p.kind == kind && lists(p.container.as_deref(), container) && (audio || lists(p.video_codec.as_deref(), item.codec("Video"))) && lists(p.audio_codec.as_deref(), item.codec("Audio"))
    })
}

#[cfg(test)]
mod tests {
    use super::direct_cap;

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
}
