//! Live TV: the tuners and listing providers an admin sets up, the channels and programmes the guide refresh stores, and the streams.

use laravel::validation::{Valid, ValidRequest};
use std::collections::{HashMap, HashSet};

use laravel::http::NoContent;
use laravel::config::Section;
use laravel::db;
use laravel::model::{create, update};
use crate::openapi::UseApi;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::config::server::{Server, server_id};
use crate::config::transcoding::Transcoding;
use crate::jellyfin::api::browse::Paging;
use crate::jellyfin::api::users::UserChoice;
use crate::jellyfin::api::listing::Page;
use crate::jellyfin::defaults;
use crate::jellyfin::api::{dashboard, items, playback};
use crate::jellyfin::auth;
use crate::jellyfin::configuration::{ListingsProviderInfo, TunerHostInfo};
use crate::jellyfin::item_attributes::ticks_time;
use crate::jellyfin::live_tv::{hdhomerun, hls};
use crate::jellyfin::media;
use crate::jellyfin::resources::{self, NameId, csv_ids};
use crate::jellyfin::scoped::Scoped;
use crate::jobs::RefreshGuide;
use crate::models::{Channel, Item, ListingProvider, NameFavorite, Program, SeriesTimer, Timer, TunerHost, User};
use crate::policies::AdminPolicy;

mod views;
pub use views::{ChannelView, ProgramView};

/// The `id` of a delete, or the `providerId` of a mapping list.
#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    id: Option<String>,
    provider_id: Option<String>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct NameValue {
    name: String,
    value: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Mapping {
    name: String,
    provider_channel_name: String,
    provider_channel_id: String,
    id: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct MappingOptions {
    tuner_channels: Vec<NameValue>,
    provider_channels: Vec<NameValue>,
    mappings: Vec<Mapping>,
    provider_name: &'static str,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Default)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct MapChannel {
    provider_id: String,
    tuner_channel_id: String,
    provider_channel_id: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Service {
    name: &'static str,
    status: &'static str,
    has_update_available: bool,
    is_visible: bool,
    tuners: [String; 0],
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct LiveTvInfo {
    services: Vec<Service>,
    is_enabled: bool,
    enabled_users: Vec<String>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct GuideInfo {
    #[serde(serialize_with = "ticks_time")]
    #[schemars(with = "String")]
    start_date: Timestamp,
    #[serde(serialize_with = "ticks_time")]
    #[schemars(with = "String")]
    end_date: Timestamp,
}

/// The body of `POST /live_tv/programs`: the same filters, in Jellyfin's PascalCase, with the channel ids as an array.
// Not merged with `ProgramQuery`: the query extractor needs `QueryInput`, `Validate` rejects `deserialize_with`, and `Newtype` needs a DB-bindable inner type.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[derive(Default)]
#[serde(rename_all = "PascalCase", default)]
#[validate(anyone)]
pub struct ProgramSearch {
    channel_ids: Vec<String>,
    min_start_date: Option<String>,
    max_start_date: Option<String>,
    min_end_date: Option<String>,
    max_end_date: Option<String>,
    has_aired: Option<bool>,
    is_airing: Option<bool>,
    is_movie: Option<bool>,
    is_series: Option<bool>,
    is_news: Option<bool>,
    is_sports: Option<bool>,
    is_kids: Option<bool>,
    #[schemars(extend("default" = 0))]
    start_index: Option<u64>,
    limit: Option<u64>,
    fields: Vec<String>,
    genres: Vec<String>,
    series_timer_id: Option<String>,
    library_series_id: Option<String>,
    sort_by: Vec<String>,
    sort_order: Option<String>,
    #[serde(default = "defaults::yes")]
    enable_total_record_count: bool,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProgramQuery {
    channel_ids: Option<String>,
    min_start_date: Option<String>,
    max_start_date: Option<String>,
    min_end_date: Option<String>,
    max_end_date: Option<String>,
    has_aired: Option<bool>,
    is_airing: Option<bool>,
    is_movie: Option<bool>,
    is_series: Option<bool>,
    is_news: Option<bool>,
    is_sports: Option<bool>,
    is_kids: Option<bool>,
    #[serde(default)]
    start_index: u64,
    limit: Option<u64>,
    #[serde(default)]
    fields: String,
    #[serde(default)]
    genres: String,
    series_timer_id: Option<String>,
    library_series_id: Option<String>,
    #[serde(default)]
    sort_by: String,
    #[serde(default)]
    sort_order: String,
    #[serde(default = "defaults::yes")]
    enable_total_record_count: bool,
}

impl From<ProgramSearch> for ProgramQuery {
    fn from(s: ProgramSearch) -> Self {
        let channel_ids = (!s.channel_ids.is_empty()).then(|| s.channel_ids.join(","));
        ProgramQuery { channel_ids, min_start_date: s.min_start_date, max_start_date: s.max_start_date, min_end_date: s.min_end_date, max_end_date: s.max_end_date, has_aired: s.has_aired, is_airing: s.is_airing, is_movie: s.is_movie, is_series: s.is_series, is_news: s.is_news, is_sports: s.is_sports, is_kids: s.is_kids, start_index: s.start_index.unwrap_or(0), limit: s.limit, fields: s.fields.join(","),
            genres: s.genres.join(","), series_timer_id: s.series_timer_id, library_series_id: s.library_series_id, sort_by: s.sort_by.join(","),
            sort_order: s.sort_order.unwrap_or_default(), enable_total_record_count: s.enable_total_record_count }
    }
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Limit {
    limit: Option<u64>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct MediaSource {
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
pub struct LiveMediaStream {
    #[serde(rename = "Type")]
    kind: &'static str,
    index: i32,
    is_interlaced: bool,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CloseStream {
    #[serde(default)]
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

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct LivePlayback {
    media_sources: Vec<MediaSource>,
    play_session_id: String,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct Countries {}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct TunerType {
    name: &'static str,
    id: &'static str,
}

/// Jellyfin queues a guide refresh when a tuner or a listing provider is added or removed; a failed refresh does not undo the change.
async fn refresh_guide() {
    if let Err(error) = RefreshGuide.dispatch().await {
        tracing::warn!(?error, "guide refresh failed");
    }
}

fn uuid(id: Option<&str>) -> laravel::Result<Uuid> {
    id.and_then(resources::parse_id).or_abort(404)
}

/// `POST /live_tv/tuner_hosts`: an M3U playlist, or an HDHomeRun device whose tuner count it reports.
pub async fn store_tuner_host(Authenticated(me): Authenticated<User>, Valid(info): Valid<TunerHostInfo>) -> laravel::Result<Json<TunerHostInfo>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let (id, kind, url) = (info.id.unwrap_or_default(), info.type_.unwrap_or_default(), info.url.unwrap_or_default());
    if !matches!(kind.as_str(), "m3u" | "hdhomerun") || url.is_empty() {
        return Err(laravel::abort(400));
    }
    let tuner_count = if kind == "hdhomerun" { hdhomerun::tuner_count(&url).await? } else { info.tuner_count.unwrap_or_default().max(0) };
    // What a tuner leaves out takes the default of Jellyfin's `TunerHostInfo`.
    let import_favorites_only = info.import_favorites_only.unwrap_or(false);
    let allow_hw_transcoding = info.allow_hw_transcoding.unwrap_or(true);
    let allow_fmp4_transcoding_container = info.allow_fmp4_transcoding_container.unwrap_or(false);
    let allow_stream_sharing = info.allow_stream_sharing.unwrap_or(true);
    let fallback_max_streaming_bitrate = info.fallback_max_streaming_bitrate.unwrap_or(30_000_000).max(0);
    let enable_stream_looping = info.enable_stream_looping.unwrap_or(false);
    let user_agent = info.user_agent.filter(|a| !a.trim().is_empty());
    let ignore_dts = info.ignore_dts.unwrap_or(true);
    let read_at_native_framerate = info.read_at_native_framerate.unwrap_or(false);
    // Jellyfin's SaveTunerHost replaces the tuner of the same id, and adds one otherwise.
    let existing = match resources::parse_id(&id) {
        Some(id) => TunerHost::find(id).await?,
        None => None,
    };
    let host = match existing {
        Some(mut host) => {
            update!(host { kind: kind, url: url, friendly_name: info.friendly_name, tuner_count: tuner_count, import_favorites_only: import_favorites_only, allow_hw_transcoding: allow_hw_transcoding, allow_fmp4_transcoding_container: allow_fmp4_transcoding_container, allow_stream_sharing: allow_stream_sharing, fallback_max_streaming_bitrate: fallback_max_streaming_bitrate, enable_stream_looping: enable_stream_looping, user_agent: user_agent, ignore_dts: ignore_dts, read_at_native_framerate: read_at_native_framerate }).await?;
            host
        }
        None => create!(TunerHost { kind, url, friendly_name: info.friendly_name, tuner_count, import_favorites_only, allow_hw_transcoding, allow_fmp4_transcoding_container, allow_stream_sharing, fallback_max_streaming_bitrate, enable_stream_looping, user_agent, ignore_dts, read_at_native_framerate }).await?,
    };
    store_tuner_hosts().await?;
    refresh_guide().await;
    Ok(Json(host_info(host)))
}

fn host_info(host: TunerHost) -> TunerHostInfo {
    TunerHostInfo {
        id: Some(host.id.simple().to_string()),
        type_: Some(host.kind),
        url: Some(host.url),
        friendly_name: host.friendly_name,
        tuner_count: Some(host.tuner_count),
        import_favorites_only: Some(host.import_favorites_only),
        allow_hw_transcoding: Some(host.allow_hw_transcoding),
        allow_fmp4_transcoding_container: Some(host.allow_fmp4_transcoding_container),
        allow_stream_sharing: Some(host.allow_stream_sharing),
        fallback_max_streaming_bitrate: Some(host.fallback_max_streaming_bitrate),
        enable_stream_looping: Some(host.enable_stream_looping),
        user_agent: host.user_agent,
        ignore_dts: Some(host.ignore_dts),
        read_at_native_framerate: Some(host.read_at_native_framerate),
        ..Default::default()
    }
}

/// Writes the tuners into `livetv.json`'s `TunerHosts`, where Jellyfin keeps them and the dashboard lists them from.
async fn store_tuner_hosts() -> laravel::Result<()> {
    let hosts: Vec<TunerHostInfo> = TunerHost::query().get().await?.into_iter().map(host_info).collect();
    let mut stored = dashboard::section("livetv", laravel::config().section::<Server>()).await?;
    stored["TunerHosts"] = serde_json::to_value(hosts)?;
    dashboard::save("livetv", &stored).await
}

/// Writes the guide providers into `livetv.json`'s `ListingProviders`, where the dashboard lists them from.
async fn store_listing_providers() -> laravel::Result<()> {
    let providers: Vec<ListingsProviderInfo> = ListingProvider::query().get().await?.into_iter().map(|p| ListingsProviderInfo { id: Some(p.id.simple().to_string()), type_: Some(p.kind), path: Some(p.path), ..Default::default() }).collect();
    let mut stored = dashboard::section("livetv", laravel::config().section::<Server>()).await?;
    stored["ListingProviders"] = serde_json::to_value(providers)?;
    dashboard::save("livetv", &stored).await
}

/// `DELETE /live_tv/tuner_hosts?id=`: its channels and their programmes go with it.
pub async fn destroy_tuner_host(Authenticated(me): Authenticated<User>, Query(q): Query<Target>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    TunerHost::find(uuid(q.id.as_deref())?).await?.or_abort(404)?.delete().await?;
    store_tuner_hosts().await?;
    refresh_guide().await;
    Ok(NoContent)
}

/// `GET /live_tv/tuner_hosts/types`
pub async fn tuner_types(Authenticated(_): Authenticated<User>) -> Json<[TunerType; 2]> {
    Json([TunerType { name: "M3U Tuner", id: "m3u" }, TunerType { name: "HD Homerun", id: "hdhomerun" }])
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverQuery {
    #[serde(default)]
    new_devices_only: bool,
}

/// `GET /live_tv/tuners/discover`: the HDHomeRun devices of the local network; `newDevicesOnly` leaves out the ones added.
pub async fn discover(Authenticated(me): Authenticated<User>, Query(query): Query<DiscoverQuery>) -> laravel::Result<Json<Vec<TunerHostInfo>>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let mut found = hdhomerun::discover().await;
    if query.new_devices_only {
        // shortcut: Jellyfin matches the added devices by DeviceId, which we do not store; the address stands for it.
        let added: Vec<String> = TunerHost::query().get().await?.into_iter().map(|h| h.url.trim_end_matches('/').trim_start_matches("http://").to_ascii_lowercase()).collect();
        found.retain(|d| !d.url.as_deref().is_some_and(|u| added.contains(&u.trim_start_matches("http://").to_ascii_lowercase())));
    }
    Ok(Json(found))
}

/// `POST /live_tv/tuners/{id}/reset`: Jellyfin's own live TV service resets nothing either (`DefaultLiveTvService.ResetTuner`).
pub async fn reset_tuner(Authenticated(me): Authenticated<User>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    Ok(NoContent)
}

/// `POST /live_tv/listing_providers`: an XMLTV guide by URL or by path on the media disk.
pub async fn store_listing_provider(Authenticated(me): Authenticated<User>, Valid(info): Valid<ListingsProviderInfo>) -> laravel::Result<Json<ListingsProviderInfo>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let (kind, path) = (info.type_.unwrap_or_default(), info.path.unwrap_or_default());
    if kind != "xmltv" || path.is_empty() || path.split('/').any(|s| s == "..") {
        return Err(laravel::abort(400));
    }
    let provider = create!(ListingProvider { kind, path, channels: db::Json(Vec::new()) }).await?;
    store_listing_providers().await?;
    refresh_guide().await;
    Ok(Json(ListingsProviderInfo { id: Some(provider.id.simple().to_string()), type_: Some(provider.kind), path: Some(provider.path), ..Default::default() }))
}

/// `DELETE /live_tv/listing_providers?id=`
pub async fn destroy_listing_provider(Authenticated(me): Authenticated<User>, Query(q): Query<Target>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    ListingProvider::find(uuid(q.id.as_deref())?).await?.or_abort(404)?.delete().await?;
    store_listing_providers().await?;
    refresh_guide().await;
    Ok(NoContent)
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct DefaultListingProvider {
    enabled_tuners: [&'static str; 0],
    enable_all_tuners: bool,
    news_categories: [&'static str; 4],
    sports_categories: [&'static str; 4],
    kids_categories: [&'static str; 5],
    movie_categories: [&'static str; 1],
    channel_mappings: [NameValue; 0],
}

/// `GET /live_tv/listing_providers/default`: a fresh `ListingsProviderInfo`'s constructor defaults; no id or type.
pub async fn default_listing_provider(Authenticated(_): Authenticated<User>) -> Json<DefaultListingProvider> {
    Json(DefaultListingProvider {
        enabled_tuners: [],
        enable_all_tuners: true,
        news_categories: ["news", "journalism", "documentary", "current affairs"],
        sports_categories: ["sports", "basketball", "baseball", "football"],
        kids_categories: ["kids", "family", "children", "childrens", "disney"],
        movie_categories: ["movie"],
        channel_mappings: [],
    })
}

/// `GET /live_tv/listing_providers/lineups?id=`: the guide channels of the provider; without a known provider (SchedulesDirect's lineups are not offered) it is a 404, as Jellyfin's ResourceNotFound.
pub async fn lineups(Authenticated(_): Authenticated<User>, Query(q): Query<Target>) -> laravel::Result<Json<Vec<NameId>>> {
    let provider = ListingProvider::find(uuid(q.id.as_deref())?).await?.or_abort(404)?;
    Ok(Json(provider.channels.iter().map(|c| NameId { name: c.name.clone(), id: c.id.clone() }).collect()))
}

/// `GET /live_tv/listing_providers/schedules_direct/countries`
pub async fn countries(Authenticated(_): Authenticated<User>) -> Json<Countries> {
    Json(Countries {})
}

/// `GET /live_tv/listing_providers/schedules_direct/headends`: SchedulesDirect is not offered, so no headend exists.
pub async fn headends(Authenticated(_): Authenticated<User>) -> Json<[NameId; 0]> {
    Json([])
}

/// `GET /live_tv/channel_mapping_options?providerId=`: the tuner channels, the guide's channels and the pairs mapped so far.
pub async fn channel_mapping_options(Authenticated(me): Authenticated<User>, Query(q): Query<Target>) -> laravel::Result<Json<MappingOptions>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let provider = ListingProvider::find(uuid(q.provider_id.as_deref())?).await?.or_abort(404)?;
    let channels = Channel::query().order_by(Channel::name).get().await?;
    let guide_names: HashMap<&str, &str> = provider.channels.iter().map(|c| (c.id.as_str(), c.name.as_str())).collect();
    Ok(Json(MappingOptions {
        tuner_channels: channels.iter().map(|c| NameValue { name: c.name.clone(), value: c.id.simple().to_string() }).collect(),
        provider_channels: provider.channels.iter().map(|c| NameValue { name: c.name.clone(), value: c.id.clone() }).collect(),
        mappings: channels
            .iter()
            .filter_map(|c| {
                let guide = c.guide_id.as_deref()?;
                Some(Mapping { name: c.name.clone(), provider_channel_name: guide_names.get(guide).copied().unwrap_or_default().to_owned(), provider_channel_id: guide.to_owned(), id: c.id.simple().to_string() })
            })
            .collect(),
        provider_name: "XmlTV",
    }))
}

/// `POST /live_tv/channel_mappings`: pairs a tuner channel with a guide channel; the refresh then reads its programmes.
pub async fn map_channel(Authenticated(me): Authenticated<User>, Valid(body): Valid<MapChannel>) -> laravel::Result<Scoped<(ProgramView, ChannelView), Channel>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    ListingProvider::find(uuid(Some(&body.provider_id))?).await?.or_abort(404)?;
    let mut channel = Channel::find(uuid(Some(&body.tuner_channel_id))?).await?.or_abort(404)?;
    update!(channel { guide_id: Some(body.provider_channel_id) }).await?;
    let view = channel_view(std::slice::from_ref(&channel), server_id(), None).await?;
    let programs = ProgramView::of(server_id(), view.airing.values(), true).await?;
    Ok(Scoped((programs, view), channel))
}

/// `GET /live_tv/info`: one service, enabled once a tuner exists, and the users whose policy allows live TV.
pub async fn info(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<LiveTvInfo>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    // LiveTvManager.cs:1204-1224: one built-in service, always enabled; a user is listed once a tuner exists.
    let tuners = TunerHost::query().count().await? > 0;
    let enabled_users = User::query().get().await?.iter().filter(|u| tuners && resources::policy(u).enable_live_tv_access).map(|u| u.id.simple().to_string()).collect();
    let service = Service { name: "Emby", status: "Ok", has_update_available: false, is_visible: false, tuners: [] };
    Ok(Json(LiveTvInfo { services: vec![service], is_enabled: true, enabled_users }))
}

/// `GET /live_tv/guide_info`: the first start and the last end of the programmes.
pub async fn guide_info(Authenticated(me): Authenticated<User>) -> laravel::Result<Json<GuideInfo>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    // GuideManager.cs:89-98: now and the 7 default guide days, whatever the programmes.
    let now = laravel::now().timestamp();
    let week = Timestamp::from_second(now.as_second() + 7 * 86_400)?;
    Ok(Json(GuideInfo { start_date: now, end_date: week }))
}

/// `GET /live_tv/channels`: the channels by name, a page at a time.
pub async fn channels(Authenticated(me): Authenticated<User>, Query(who): Query<UserChoice>, Query(page): Query<Paging>, Query(q): Query<ChannelQuery>) -> laravel::Result<Scoped<(ProgramView, ChannelView), Page<Channel>>> {
    let user = who.user(me).await?;
    channel_page(&user, page.start_index, page.limit, q.is_favorite, server_id()).await
}

/// The channels as `/live_tv/channels` and `/items?IncludeItemTypes=TvChannel` list them, after the live TV access check.
pub(crate) async fn channel_page(me: &User, start_index: u64, limit: Option<u64>, is_favorite: Option<bool>, server_id: &str) -> laravel::Result<Scoped<(ProgramView, ChannelView), Page<Channel>>> {
    let mut channels = Channel::query().get().await?;
    if let Some(wanted) = is_favorite {
        let favorites = favorites(me).await?;
        channels.retain(|c| favorites.contains(&c.id.simple().to_string()) == wanted);
    }
    channels.sort_by_cached_key(sort_name);
    let total_record_count = channels.len() as u64;
    let page: Vec<Channel> = channels.into_iter().skip(start_index as usize).take(limit.map_or(usize::MAX, |l| l as usize)).collect();
    paged(page, total_record_count, start_index, me, server_id).await
}

/// A page of channels with their programmes on air, as `/live_tv/channels` and a query of items by ids answer it.
pub async fn paged(page: Vec<Channel>, total_record_count: u64, start_index: u64, me: &User, server_id: &str) -> laravel::Result<Scoped<(ProgramView, ChannelView), Page<Channel>>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let view = channel_view(&page, server_id, Some(me)).await?;
    let programs = ProgramView::of(server_id, view.airing.values(), true).await?;
    Ok(Scoped((programs, view), Page { items: page, total_record_count, start_index, owner_id: None }))
}

/// LiveTvChannel.cs:108-116: channels without a number first, then by number, then by name.
fn sort_name(channel: &Channel) -> String {
    match channel.number.as_deref().and_then(|n| n.parse::<f64>().ok()) {
        Some(n) => format!("{n:016.5}-{}", channel.name),
        None => format!("{}-{}", channel.number.as_deref().unwrap_or_default(), channel.name),
    }
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChannelQuery {
    is_favorite: Option<bool>,
}

/// `GET /channels/{id}/features` and `/items`: no channel plugin is installed, so no id names a channel; Jellyfin's null channel is an ArgumentException, a 400.
pub async fn not_a_channel(Authenticated(me): Authenticated<User>, Query(who): Query<UserChoice>) -> laravel::Result<NoContent> {
    who.user(me).await?;
    Err(laravel::abort(400))
}

/// `GET /live_tv/channels/{id}`: a channel, else the library item of that id as Jellyfin's `GetItemById` finds it.
pub async fn channel(Authenticated(me): Authenticated<User>, Query(who): Query<UserChoice>, Params(id): Params<String>, request: Request) -> laravel::Result<UseApi<Response, Json<Channel>>> {
    let user = who.user(me.clone()).await?;
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let Some(channel) = Channel::find(uuid(Some(&id))?).await? else {
        return Ok(Response::new(items::show(Authenticated(user), Query(UserChoice::default()), Params(id), request).await?.into_inner()).into());
    };
    Ok(one(&channel, &user, server_id()).await?.into_response().into())
}

/// One channel with its programme on air, as `/live_tv/channels/{id}` and `/items/{id}` answer it.
pub async fn one<'a>(channel: &'a Channel, me: &User, server_id: &str) -> laravel::Result<Scoped<(ProgramView, ChannelView), &'a Channel>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let view = ChannelView { detail: true, ..channel_view(std::slice::from_ref(channel), server_id, Some(me)).await? };
    let programs = ProgramView::of(server_id, view.airing.values(), true).await?;
    Ok(Scoped((programs, view), channel))
}

/// `GET /live_tv/programs`: the programmes matching the filters, by start.
pub async fn programs(Authenticated(me): Authenticated<User>, Query(who): Query<UserChoice>, Query(q): Query<ProgramQuery>) -> laravel::Result<Scoped<ProgramView, Page<Program>>> {
    who.user(me.clone()).await?;
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    list(q, server_id()).await
}

/// `POST /live_tv/programs`: the same filters as the body, in Jellyfin's PascalCase; a list is read as a comma-separated one.
pub async fn search_programs(Authenticated(me): Authenticated<User>, Valid(body): Valid<ProgramSearch>) -> laravel::Result<Scoped<ProgramView, Page<Program>>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    list(body.into(), server_id()).await
}

async fn list(q: ProgramQuery, server_id: &str) -> laravel::Result<Scoped<ProgramView, Page<Program>>> {
    let now = laravel::now().timestamp();
    let mut base = Program::query();
    if let Some(ids) = &q.channel_ids {
        let ids: Vec<Uuid> = csv_ids(ids);
        base = base.filter(Program::channel_id.is_in(&ids));
    }
    if let Some(at) = when(&q.min_start_date)? {
        base = base.filter(Program::start_date.ge(at));
    }
    if let Some(at) = when(&q.max_start_date)? {
        base = base.filter(Program::start_date.le(at));
    }
    if let Some(at) = when(&q.min_end_date)? {
        base = base.filter(Program::end_date.ge(at));
    }
    if let Some(at) = when(&q.max_end_date)? {
        base = base.filter(Program::end_date.le(at));
    }
    match q.has_aired {
        Some(true) => base = base.filter(Program::end_date.le(now)),
        Some(false) => base = base.filter(Program::end_date.gt(now)),
        None => {}
    }
    match q.is_airing {
        Some(true) => base = base.filter(Program::start_date.le(now) & Program::end_date.gt(now)),
        Some(false) => base = base.filter(Program::start_date.gt(now) | Program::end_date.le(now)),
        None => {}
    }
    for (flag, is) in [(q.is_movie, Program::is_movie), (q.is_series, Program::is_series), (q.is_news, Program::is_news), (q.is_sports, Program::is_sports), (q.is_kids, Program::is_kids)] {
        if let Some(value) = flag {
            base = base.filter(is.eq(value));
        }
    }
    // Genres are the JSON array of categories: a substring match on the quoted name is exact for plain names.
    let genres = resources::csv(&q.genres).into_iter().map(|g| db::col("categories").contains(format!("\"{g}\"")));
    if let Some(any) = genres.reduce(|a, b| a | b) {
        base = base.filter(any);
    }
    if let Some(id) = &q.series_timer_id {
        // A programme belongs to a series timer by its title, or by a booked timer of that series.
        let id = resources::parse_id(id).unwrap_or_default();
        let named = Program::title.is_in(SeriesTimer::query().filter(SeriesTimer::id.eq(id)).select_column(SeriesTimer::name));
        let booked = Program::id.is_in(Timer::query().filter(Timer::series_timer_id.eq(id) & Timer::status.ne("Cancelled")).select_column(Timer::program_id));
        base = base.filter(named | booked);
    }
    if let Some(id) = &q.library_series_id {
        // Jellyfin matches a library series to the programmes by its name.
        let id = resources::parse_id(id).unwrap_or_default();
        base = base.filter(Program::title.is_in(Item::query().filter(Item::id.eq(id)).select_column(Item::name)));
    }
    let counted = base.clone();
    let start_index = q.start_index;
    let desc = q.sort_order == "Descending";
    let mut fields: Vec<String> = resources::csv(&q.sort_by).into_iter().filter(|f| matches!(f.as_str(), "StartDate" | "Name")).collect();
    if fields.is_empty() {
        fields.push("StartDate".to_owned());
    }
    let mut ordered = base;
    for field in fields {
        let field = field.as_str();
        ordered = match field {
            "Name" => ordered.order_by(if desc { Program::title.desc() } else { Program::title.asc() }),
            _ => ordered.order_by(if desc { Program::start_date.desc() } else { Program::start_date.asc() }),
        };
    }
    // The title breaks the ties of the start, so equal starts keep a stable order.
    let found = ordered.order_by(Program::title).offset(start_index);
    let programs = match q.limit {
        Some(limit) => found.limit(limit),
        None => found,
    }
    .get()
    .await?;
    let total_record_count = if !q.enable_total_record_count { start_index + programs.len() as u64 } else { super::listing::total(&counted, start_index, q.limit, programs.len()).await? };
    let hide_genres = !resources::csv(&q.fields).iter().any(|f| f.eq_ignore_ascii_case("Genres"));
    let view = ProgramView::of(server_id, &programs, hide_genres).await?;
    Ok(Scoped(view, Page { items: programs, total_record_count, start_index, owner_id: None }))
}

/// `GET /live_tv/programs/recommended`: the programmes on now or coming up, by start.
pub async fn recommended(Authenticated(me): Authenticated<User>, Query(who): Query<UserChoice>, Query(q): Query<ProgramQuery>) -> laravel::Result<Scoped<ProgramView, Page<Program>>> {
    who.user(me.clone()).await?;
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    list(q, server_id()).await
}

/// `GET /live_tv/programs/{id}`: a programme, else the library item of that id as Jellyfin's `GetItemById` finds it.
pub async fn program(Authenticated(me): Authenticated<User>, Query(who): Query<UserChoice>, Params(id): Params<String>, request: Request) -> laravel::Result<UseApi<Response, Json<Program>>> {
    let user = who.user(me.clone()).await?;
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let Some(program) = Program::find(uuid(Some(&id))?).await? else {
        return Ok(Response::new(items::show(Authenticated(user), Query(UserChoice::default()), Params(id), request).await?.into_inner()).into());
    };
    Ok(one_program(&program, &user, server_id()).await?.into_response().into())
}

/// One programme with its channel's name, as `/live_tv/programs/{id}` and `/items/{id}` answer it.
pub(crate) async fn one_program<'a>(program: &'a Program, me: &User, server_id: &str) -> laravel::Result<Scoped<ProgramView, &'a Program>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let mut view = ProgramView::of(server_id, [program], false).await?;
    view.channel_names = Some(Channel::find(program.channel_id).await?.map(|c| (c.id, c.name)).into_iter().collect());
    Ok(Scoped(view, program))
}

/// The programmes of `ids` as `/items?ids=` lists them; none for a user without Live TV.
pub(crate) async fn program_page(ids: &[Uuid], me: &User, server_id: &str) -> laravel::Result<Option<Scoped<ProgramView, Page<Program>>>> {
    if !AdminPolicy::live_tv_access(me) {
        return Ok(None);
    }
    let programs = Program::query().filter(Program::id.is_in(ids)).order_by(Program::start_date).get().await?;
    if programs.is_empty() {
        return Ok(None);
    }
    let total_record_count = programs.len() as u64;
    let view = ProgramView::of(server_id, &programs, true).await?;
    Ok(Some(Scoped(view, Page { items: programs, total_record_count, start_index: 0, owner_id: None })))
}

/// `POST /live_streams/open`: the channel named by `ItemId` as a media source that plays through its stream file.
pub async fn open_stream(Authenticated(me): Authenticated<User>, Query(who): Query<UserChoice>, input: ValidRequest<OpenStream>) -> laravel::Result<Json<LiveStreamResponse>> {
    who.user(me.clone()).await?;
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let channel = Channel::find(uuid(input.item_id.as_deref())?).await?.or_abort(404)?;
    let token = auth::token(input.request(), crate::jellyfin::api::dashboard::legacy_authorization().await?).unwrap_or_default();
    Ok(Json(LiveStreamResponse { media_source: media_source(&channel, &token) }))
}

/// `POST /live_streams/close`: stops the channel's live encode; its next viewer starts a new one.
pub async fn close_stream(Authenticated(me): Authenticated<User>, Query(close): Query<CloseStream>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    if let Some(id) = resources::parse_id(&close.live_stream_id) {
        hls::stop(id);
    }
    Ok(NoContent)
}

/// `GET /live_streams/media_info?liveStreamId=`: the media source of an open stream (its id is the channel's).
pub async fn stream_info(Authenticated(me): Authenticated<User>, Query(q): Query<CloseStream>, request: Request) -> laravel::Result<Json<LiveStreamResponse>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let channel = find_channel(&q.live_stream_id).await?.or_abort(404)?;
    let token = auth::token(&request, crate::jellyfin::api::dashboard::legacy_authorization().await?).unwrap_or_default();
    Ok(Json(LiveStreamResponse { media_source: media_source(&channel, &token) }))
}

/// `GET /videos/{id}/{master,main,live}.m3u8`: a channel plays live through `live_tv::hls`; anything else goes to `playback::playlist`.
pub async fn playlist(Authenticated(me): Authenticated<User>, Params(id): Params<String>, output: Query<crate::hls::Output>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Playlist>> {
    let Some(channel) = find_channel(&id).await? else {
        return playback::playlist(Authenticated(me), Params(id), output, transcoding, request).await;
    };
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let query = request.uri().query().unwrap_or_default().to_owned();
    let body = if request.uri().path().ends_with("/master.m3u8") {
        format!("#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=8160000,CODECS=\"avc1.640028,mp4a.40.2\"\nlive.m3u8?{query}\n")
    } else {
        hls::playlist(&channel, &query).await?
    };
    Ok(body.with_header("content-type", "application/vnd.apple.mpegurl").into())
}

/// `GET /videos/{id}/hls/live/{n}.ts`: a live segment; other HLS segments go to `playback::segment`.
pub async fn segment(Authenticated(me): Authenticated<User>, Params((id, playlist, segment)): Params<(String, String, String)>, output: Query<crate::hls::Output>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<UseApi<Response, media::Video>> {
    if playlist == "live"
        && let Some(channel) = find_channel(&id).await? {
            me.authorize(AdminPolicy::live_tv_access, ()).await?;
            let n: u32 = segment.trim_end_matches(".ts").parse().ok().or_abort(404)?;
            return Ok(hls::segment(channel.id, n)?.with_header("content-type", "video/mp2t").into());
        }
    playback::segment(Authenticated(me), Params((id, playlist, segment)), output, transcoding, request).await}

async fn find_channel(id: &str) -> laravel::Result<Option<Channel>> {
    match resources::parse_id(id) {
        Some(id) => Channel::find(id).await,
        None => Ok(None),
    }
}

/// `GET /live_tv/live_stream_files/{id}/{file}`: the tuner's own stream, reached by a redirect.
/// shortcut: the stream id is the channel id and the tuner is not proxied, so clients fetch it from the tuner directly.
pub async fn stream_file(Authenticated(me): Authenticated<User>, Params((id, _file)): Params<(String, String)>) -> laravel::Result<Redirect> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let channel = Channel::find(uuid(Some(&id))?).await?.or_abort(404)?;
    Ok(Redirect::to(channel.stream_url))
}

/// `GET|POST /items/{id}/playback_info`: a channel answers with its stream; anything else goes to `playback::info`.
pub async fn playback_info(Authenticated(me): Authenticated<User>, Query(who): Query<UserChoice>, Params(id): Params<String>, Query(choice): Query<playback::StreamChoice>, input: ValidRequest<playback::PlaybackInfoBody>) -> laravel::Result<UseApi<Response, Json<playback::PlaybackInfo>>> {
    let user = Authenticated(who.user(me).await?);
    // An item answers without asking the channels: an id is only one of them.
    let item = match resources::parse_id(&id) { Some(id) => crate::jellyfin::api::items::find_visible(id, &user).await?, None => None };
    let channel = if item.is_some() { None } else { find_channel(&id).await? };
    let Some(channel) = channel else {
        return Ok(playback::info_for(item, user.0, choice, input).await?.into_response().into());
    };
    user.authorize(AdminPolicy::live_tv_access, ()).await?;
    let token = auth::token(input.request(), crate::jellyfin::api::dashboard::legacy_authorization().await?).unwrap_or_default();
    Ok(Json(LivePlayback { media_sources: vec![media_source(&channel, &token)], play_session_id: laravel::str::random(32) }).into_response().into())
}

fn media_source(channel: &Channel, token: &str) -> MediaSource {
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

/// A short tag for a logo address; `images::item` serves the logo for it.
pub(crate) fn logo_tag(logo: &str) -> String {
    hex::encode(&Sha256::digest(logo)[..8])
}

/// A query time as the client wrote it; an unreadable one is a bad request.
fn when(text: &Option<String>) -> laravel::Result<Option<Timestamp>> {
    text.as_deref().map(|t| t.parse::<Timestamp>().map_err(|_| laravel::abort(400))).transpose()
}

/// Channels with the programme on air now, in one query.
/// The channel ids the user marked favorite: a channel has no item row, so its favorite is a `name_favorites` row.
async fn favorites(user: &User) -> laravel::Result<HashSet<String>> {
    Ok(NameFavorite::query().filter(NameFavorite::user_id.eq(user.id)).pluck(NameFavorite::name_id).await?.into_iter().collect())
}

/// The programmes on air now and the favorites of `user`, for a page of channels.
async fn channel_view(channels: &[Channel], server_id: &str, user: Option<&User>) -> laravel::Result<ChannelView> {
    if channels.is_empty() {
        return Ok(ChannelView::default());
    }
    let favorites = match user {
        Some(user) => Some(favorites(user).await?),
        None => None,
    };
    let ids: Vec<Uuid> = channels.iter().map(|c| c.id).collect();
    let now = laravel::now().timestamp();
    let airing: HashMap<Uuid, Program> = Program::query()
        .filter(Program::channel_id.is_in(&ids) & Program::start_date.le(now) & Program::end_date.gt(now))
        .get()
        .await?
        .into_iter()
        .map(|p| (p.channel_id, p))
        .collect();
    Ok(ChannelView { server_id: server_id.to_owned(), favorites, airing, detail: false })
}
