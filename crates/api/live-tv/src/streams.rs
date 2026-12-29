//! The streams of Live TV: the media source a channel plays through, its open and close, and the tuner's own stream as it arrives.

use laravel::http::{NoContent, Streamed, client};
use laravel::prelude::*;
use laravel::stream::StreamExt;
use laravel::validation::ValidRequest;
use serde::Serialize;

use larafin_accounts::UserChoice;
use larafin_db::{AdminPolicy, Channel, User};
use larafin_json::Json;
use larafin_live_tv::{find_channel, uuid};

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct MediaSource {
    id: String,
    name: String,
    path: String,
    protocol: &'static str,
    #[serde(rename = "Type")]
    kind: &'static str,
    container: &'static str,
    is_infinite_stream: bool,
    supports_direct_play: bool,
    supports_direct_stream: bool,
    supports_transcoding: bool,
    transcoding_url: String,
    transcoding_sub_protocol: &'static str,
    transcoding_container: &'static str,
    live_stream_id: String,
    requires_closing: bool,
    media_streams: [LiveMediaStream; 2],
}

/// The placeholder streams Jellyfin lists for a tuner source before it is probed.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct LiveMediaStream {
    #[serde(rename = "Type")]
    kind: &'static str,
    index: i32,
    is_interlaced: bool,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CloseStream {
    live_stream_id: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct LiveStreamResponse {
    media_source: MediaSource,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Default)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct OpenStream {
    item_id: Option<String>,
}

/// `POST /live_streams/open`: the channel named by `ItemId` as a media source that plays through its stream file.
pub async fn open_stream(Authenticated(me): Authenticated<User>, Query(who): Query<UserChoice>, input: ValidRequest<OpenStream>) -> laravel::Result<Json<LiveStreamResponse>> {
    who.user(me.clone()).await?;
    let channel = Channel::find(uuid(input.item_id.as_deref())?).await?.or_abort(404)?;
    let token = larafin_accounts::token(input.request(), laravel::resolve::<larafin_preferences::Preferences>().await?.legacy_authorization().await?).unwrap_or_default();
    Ok(Json(LiveStreamResponse { media_source: media_source(&channel, &token) }))
}

/// `POST /live_streams/close`: stops the channel's live encode; its next viewer starts a new one.
pub async fn close_stream(Authenticated(_): Authenticated<User>, Query(close): Query<CloseStream>) -> laravel::Result<NoContent> {
    if let Some(id) = larafin_ids::parse_id(&close.live_stream_id) {
        larafin_live_tv::hls::stop(id).await?;
    }
    Ok(NoContent)
}

/// `GET /live_streams/media_info?liveStreamId=`: the media source of an open stream (its id is the channel's).
pub async fn stream_info(Authenticated(me): Authenticated<User>, Query(q): Query<CloseStream>, request: Request) -> laravel::Result<Json<LiveStreamResponse>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let channel = find_channel(&q.live_stream_id).await?.or_abort(404)?;
    let token = larafin_accounts::token(&request, laravel::resolve::<larafin_preferences::Preferences>().await?.legacy_authorization().await?).unwrap_or_default();
    Ok(Json(LiveStreamResponse { media_source: media_source(&channel, &token) }))
}

/// `GET /live_tv/live_stream_files/{id}/{file}`: the tuner's own stream, relayed as it arrives, as Jellyfin's `ProgressiveFileStream`.
/// shortcut: the tuner is fetched per request, with no open-stream registry behind `live_streams/open`; 404 only for an unknown channel.
pub async fn stream_file(Authenticated(me): Authenticated<User>, Params((id, file)): Params<(String, String)>) -> laravel::Result<Streamed> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let container = file.strip_prefix("stream.").or_abort(404)?;
    let valid = container.len() <= 40 && container.chars().all(|c| c.is_ascii_alphanumeric() || "-._,|".contains(c));
    if !valid {
        return Err(laravel::abort(400));
    }
    let channel = Channel::find(uuid(Some(&id))?).await?.or_abort(404)?;
    let upstream = client::get(&channel.stream_url).stream().await.map_err(|_| laravel::abort(502))?;
    let chunks = upstream.chunks().take_while(|chunk| std::future::ready(chunk.is_ok())).map(|chunk| chunk.unwrap_or_default());
    Ok(Streamed::new(chunks).content_type(larafin_playback::mime(container)))
}

pub(crate) fn media_source(channel: &Channel, token: &str) -> MediaSource {
    let id = channel.id.simple().to_string();
    MediaSource {
        name: channel.name.clone(),
        path: channel.stream_url.clone(),
        protocol: "Http",
        kind: "Default",
        container: "ts",
        is_infinite_stream: true,
        supports_direct_play: false,
        supports_direct_stream: false,
        supports_transcoding: true,
        transcoding_url: format!("/videos/{id}/master.m3u8?MediaSourceId={id}&LiveStreamId={id}&VideoCodec=h264&AudioCodec=aac&SegmentContainer=ts&ApiKey={token}"),
        transcoding_sub_protocol: "hls",
        transcoding_container: "ts",
        live_stream_id: id.clone(),
        requires_closing: true,
        media_streams: [("Video", true), ("Audio", false)].map(|(kind, is_interlaced)| LiveMediaStream { kind, index: -1, is_interlaced }),
        id,
    }
}
