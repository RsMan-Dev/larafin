//! Live TV: the tuners and listing providers an admin sets up, the channels and programmes the guide refresh stores, and the streams.

use std::collections::{HashMap, HashSet};

use http::StatusCode;
use laravel::config::Section;
use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use larafin_macros::serialize_extension;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::config::server::Server;
use crate::config::transcoding::Transcoding;
use crate::jellyfin::api::browse::{Paged, Paging, name_user_data};
use crate::jellyfin::api::{dashboard, items, playback};
use crate::jellyfin::auth;
use crate::jellyfin::item_attributes::{ticks_text, ticks_time};
use crate::jellyfin::live_tv::{hdhomerun, hls};
use crate::jellyfin::resources::{self, NameId};
use crate::jellyfin::resources::UserDataResource;
use crate::jobs::RefreshGuide;
use crate::models::{Channel, ListingProvider, NameFavorite, Program, SeriesTimer, Timer, TunerHost, User};
use crate::policies::AdminPolicy;

/// A tuner as the dashboard sends and reads it; `Type` is `m3u` or `hdhomerun`.
#[laravel::input]
#[derive(Default, Serialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct TunerHostInfo {
    pub id: String,
    #[serde(rename = "Type")]
    pub kind: String,
    pub url: String,
    pub friendly_name: Option<String>,
    pub tuner_count: i32,
}

/// A listing provider as the dashboard sends and reads it; `Path` is a URL or a path on the media disk.
#[laravel::input]
#[derive(Default, Serialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct ListingsProviderInfo {
    pub id: String,
    #[serde(rename = "Type")]
    pub kind: String,
    pub path: String,
}

/// The `id` of a delete, or the `providerId` of a mapping list.
#[laravel::query]
pub struct Target {
    id: Option<String>,
    provider_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct NameValue {
    name: String,
    value: String,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Mapping {
    name: String,
    provider_channel_name: String,
    provider_channel_id: String,
    id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MappingOptions {
    tuner_channels: Vec<NameValue>,
    provider_channels: Vec<NameValue>,
    mappings: Vec<Mapping>,
    provider_name: &'static str,
}

#[laravel::input]
#[derive(Default)]
#[serde(rename_all = "PascalCase")]
pub struct MapChannel {
    provider_id: String,
    tuner_channel_id: String,
    provider_channel_id: String,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct Service {
    name: &'static str,
    status: &'static str,
    has_update_available: bool,
    is_visible: bool,
    tuners: [String; 0],
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct LiveTvInfo {
    services: Vec<Service>,
    is_enabled: bool,
    enabled_users: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct GuideInfo {
    #[serde(serialize_with = "ticks_time")]
    start_date: Timestamp,
    #[serde(serialize_with = "ticks_time")]
    end_date: Timestamp,
}

/// What a channel response knows beyond the channels: the server, the favorites of the user (`None` without one), the programmes on air.
#[derive(Default)]
pub struct ChannelView {
    server_id: String,
    favorites: Option<HashSet<String>>,
    airing: HashMap<Uuid, Program>,
    /// The channel of `GET /LiveTv/Channels/{id}`, which shows its detail; a list does not.
    detail: bool,
}

impl ChannelView {
    pub fn visible(&self, key: &str) -> bool {
        key != "Detail" || self.detail
    }
}

/// What a programme response knows beyond the programmes: the server, and the timers that record them.
#[derive(Default)]
pub struct ProgramView {
    pub server_id: String,
    /// By programme id: the timer id, the series timer id and the status a timer shows.
    pub timers: HashMap<Uuid, (Option<String>, Option<String>, Option<String>)>,
    /// Lists show Genres only when `Fields` asks for them, as Jellyfin's.
    pub hide_genres: bool,
    /// By channel id, the names a single programme or a timer's programme shows; lists show none, as Jellyfin's.
    pub channel_names: Option<HashMap<Uuid, String>>,
}

impl ProgramView {
    /// The view of `programs`, each marked with its timer and with the series timer of its title, as Jellyfin's guide marks them.
    pub async fn of<'a>(server_id: &str, programs: impl IntoIterator<Item = &'a Program>, hide_genres: bool) -> laravel::Result<Self> {
        let programs: Vec<&Program> = programs.into_iter().collect();
        let ids: Vec<Uuid> = programs.iter().map(|p| p.id).collect();
        let titles: Vec<String> = programs.iter().map(|p| p.title.clone()).collect();
        let booked: HashMap<Uuid, Timer> = Timer::query().filter(Timer::program_id.is_in(&ids) & Timer::status.ne("Cancelled")).get().await?.into_iter().filter_map(|t| Some((t.program_id?, t))).collect();
        let series: HashMap<String, Uuid> = SeriesTimer::query().filter(SeriesTimer::name.is_in(titles)).get().await?.into_iter().map(|s| (s.name, s.id)).collect();
        let timers = programs.iter().filter_map(|p| {
            let timer = booked.get(&p.id);
            let series = series.get(&p.title).copied().or(timer.and_then(|t| t.series_timer_id));
            let status = timer.map(|t| t.status.clone()).filter(|s| s != "Error");
            (timer.is_some() || series.is_some()).then(|| (p.id, (timer.map(|t| t.id.simple().to_string()), series.map(|s| s.simple().to_string()), status)))
        });
        Ok(Self { server_id: server_id.to_owned(), timers: timers.collect(), hide_genres, channel_names: None })
    }

    pub fn visible(&self, key: &str) -> bool {
        key != "Genres" || !self.hide_genres
    }
}

/// What a channel's detail adds to its list entry, as Jellyfin's item of a channel shows it: empty lists and fixed flags.
#[derive(Default, Serialize)]
#[serde(rename_all = "PascalCase")]
struct ChannelDetail {
    sort_name: String,
    tags: Vec<String>,
    genres: Vec<String>,
    genre_items: Vec<String>,
    people: Vec<String>,
    studios: Vec<String>,
    taglines: Vec<String>,
    external_urls: Vec<String>,
    remote_trailers: Vec<String>,
    chapters: Vec<String>,
    media_streams: Vec<String>,
    locked_fields: Vec<String>,
    provider_ids: HashMap<&'static str, &'static str>,
    can_delete: bool,
    can_download: bool,
    lock_data: bool,
    play_access: &'static str,
    enable_media_source_display: bool,
    local_trailer_count: u32,
    special_feature_count: u32,
}

#[serialize_extension(view = ChannelView, rename_all = "PascalCase")]
impl Channel {
    #[append]
    fn server_id(&self, view: &ChannelView) -> String {
        view.server_id.clone()
    }

    #[append(rename = "Type")]
    fn kind(&self) -> &'static str {
        "TvChannel"
    }

    #[append]
    fn media_type(&self) -> &'static str {
        "Video"
    }

    #[append]
    fn is_folder(&self) -> bool {
        false
    }

    #[append]
    fn channel_type(&self) -> &'static str {
        "TV"
    }

    #[append]
    fn channel_number(&self) -> Option<&str> {
        self.number.as_deref()
    }

    #[append(null)]
    fn channel_id(&self) -> Option<&str> {
        None
    }

    #[append]
    fn location_type(&self) -> &'static str {
        "Remote"
    }

    #[append]
    fn backdrop_image_tags(&self) -> Vec<String> {
        Vec::new()
    }

    #[append]
    fn image_blur_hashes(&self) -> HashMap<&'static str, String> {
        HashMap::new()
    }

    /// The logo's address as its tag, as `images::item` serves it.
    #[append]
    fn image_tags(&self) -> HashMap<&'static str, String> {
        self.logo.iter().map(|logo| ("Primary", logo_tag(logo))).collect()
    }

    #[append(null)]
    fn current_program(&self, view: &ChannelView) -> Option<Program> {
        view.airing.get(&self.id).cloned()
    }

    #[append]
    fn user_data(&self, view: &ChannelView) -> Option<UserDataResource> {
        let favorites = view.favorites.as_ref()?;
        let id = self.id.simple().to_string();
        let mut data = name_user_data("TvChannel", &self.name, &id, favorites.contains(&id));
        data.key = self.id.hyphenated().to_string();
        Some(data)
    }

    #[append(when = "Detail", flatten)]
    fn detail(&self) -> ChannelDetail {
        ChannelDetail {
            sort_name: format!("-{}", self.name),
            tags: self.group_title.iter().cloned().collect(),
            provider_ids: HashMap::from([("ExternalServiceId", "Emby")]),
            play_access: "Full",
            enable_media_source_display: true,
            ..Default::default()
        }
    }
}

#[serialize_extension(view = ProgramView, rename_all = "PascalCase")]
impl Program {
    #[append]
    fn server_id(&self, view: &ProgramView) -> String {
        view.server_id.clone()
    }

    #[append(rename = "Type")]
    fn kind(&self) -> &'static str {
        "Program"
    }

    #[append]
    fn media_type(&self, view: &ProgramView) -> &'static str {
        if view.channel_names.is_some() { "Video" } else { "Unknown" }
    }

    #[append(when)]
    fn channel_name(&self, view: &ProgramView) -> Option<String> {
        view.channel_names.as_ref()?.get(&self.channel_id).cloned()
    }

    #[append(rename = "StartDate")]
    fn start_text(&self) -> String {
        ticks_text(&self.start_date)
    }

    #[append(rename = "EndDate")]
    fn end_text(&self) -> String {
        ticks_text(&self.end_date)
    }

    #[append]
    fn run_time_ticks(&self) -> i64 {
        (self.end_date.as_second() - self.start_date.as_second()) * 10_000_000
    }

    #[append(when)]
    fn genres(&self) -> Vec<String> {
        self.categories.0.clone()
    }

    #[append]
    fn image_tags(&self) -> HashMap<&'static str, String> {
        self.image_url.iter().map(|url| ("Primary", logo_tag(url))).collect()
    }

    #[append]
    fn timer_id(&self, view: &ProgramView) -> Option<String> {
        view.timers.get(&self.id)?.0.clone()
    }

    #[append]
    fn series_timer_id(&self, view: &ProgramView) -> Option<String> {
        view.timers.get(&self.id)?.1.clone()
    }

    #[append]
    fn status(&self, view: &ProgramView) -> Option<String> {
        view.timers.get(&self.id)?.2.clone()
    }
}
/// The body of `POST /live_tv/programs`: the same filters, in Jellyfin's PascalCase, with the channel ids as an array.
#[laravel::input]
#[derive(Default)]
#[serde(rename_all = "PascalCase", default)]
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
    start_index: Option<u64>,
    limit: Option<u64>,
    fields: Vec<String>,
    genres: Vec<String>,
    series_timer_id: Option<String>,
    sort_by: Vec<String>,
    sort_order: Option<String>,
    enable_total_record_count: Option<bool>,
}

#[laravel::query]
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
    start_index: Option<u64>,
    limit: Option<u64>,
    fields: Option<String>,
    genres: Option<String>,
    series_timer_id: Option<String>,
    sort_by: Option<String>,
    sort_order: Option<String>,
    enable_total_record_count: Option<bool>,
}

impl From<ProgramSearch> for ProgramQuery {
    fn from(s: ProgramSearch) -> Self {
        let channel_ids = (!s.channel_ids.is_empty()).then(|| s.channel_ids.join(","));
        ProgramQuery { channel_ids, min_start_date: s.min_start_date, max_start_date: s.max_start_date, min_end_date: s.min_end_date, max_end_date: s.max_end_date, has_aired: s.has_aired, is_airing: s.is_airing, is_movie: s.is_movie, is_series: s.is_series, is_news: s.is_news, is_sports: s.is_sports, is_kids: s.is_kids, start_index: s.start_index, limit: s.limit, fields: Some(s.fields.join(",")),
            genres: (!s.genres.is_empty()).then(|| s.genres.join(",")), series_timer_id: s.series_timer_id, sort_by: (!s.sort_by.is_empty()).then(|| s.sort_by.join(",")),
            sort_order: s.sort_order, enable_total_record_count: s.enable_total_record_count }
    }
}

#[laravel::query]
pub struct Limit {
    limit: Option<u64>,
}

#[derive(Serialize)]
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
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct LiveMediaStream {
    #[serde(rename = "Type")]
    kind: &'static str,
    index: i32,
    is_interlaced: bool,
}

#[laravel::query]
pub struct CloseStream {
    live_stream_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct LiveStreamResponse {
    media_source: MediaSource,
}

#[laravel::input]
#[derive(Default)]
#[serde(rename_all = "PascalCase")]
pub struct OpenStream {
    item_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct LivePlayback {
    media_sources: Vec<MediaSource>,
    play_session_id: String,
}

#[derive(Serialize)]
pub struct Countries {}

#[derive(Serialize)]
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
pub async fn store_tuner_host(Authenticated(me): Authenticated<User>, request: Request) -> laravel::Result<Json<TunerHostInfo>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let info: TunerHostInfo = request.parse()?;
    if !matches!(info.kind.as_str(), "m3u" | "hdhomerun") || info.url.is_empty() {
        return Err(laravel::abort(400));
    }
    let tuner_count = if info.kind == "hdhomerun" { hdhomerun::tuner_count(&info.url).await? } else { info.tuner_count.max(0) };
    // Jellyfin's SaveTunerHost replaces the tuner of the same id, and adds one otherwise.
    let existing = match resources::parse_id(&info.id) {
        Some(id) => TunerHost::find(id).await?,
        None => None,
    };
    let host = match existing {
        Some(mut host) => {
            update!(host { kind: info.kind, url: info.url, friendly_name: info.friendly_name, tuner_count: tuner_count }).await?;
            host
        }
        None => create!(TunerHost { kind: info.kind, url: info.url, friendly_name: info.friendly_name, tuner_count }).await?,
    };
    store_tuner_hosts().await?;
    refresh_guide().await;
    Ok(Json(host_info(host)))
}

fn host_info(host: TunerHost) -> TunerHostInfo {
    TunerHostInfo { id: host.id.simple().to_string(), kind: host.kind, url: host.url, friendly_name: host.friendly_name, tuner_count: host.tuner_count }
}

/// A tuner in `livetv.json`, with the settings of Jellyfin's `TunerHostInfo` that we do not change at their defaults.
#[derive(Serialize)]
#[serde(rename_all = "PascalCase")]
struct StoredTunerHost {
    #[serde(flatten)]
    info: TunerHostInfo,
    #[serde(rename = "AllowHWTranscoding")]
    allow_hw_transcoding: bool,
    allow_fmp4_transcoding_container: bool,
    allow_stream_sharing: bool,
    fallback_max_streaming_bitrate: i64,
    enable_stream_looping: bool,
    ignore_dts: bool,
    read_at_native_framerate: bool,
    import_favorites_only: bool,
}

/// Writes the tuners into `livetv.json`'s `TunerHosts`, where Jellyfin keeps them and the dashboard lists them from.
async fn store_tuner_hosts() -> laravel::Result<()> {
    let hosts: Vec<StoredTunerHost> = TunerHost::query().get().await?.into_iter().map(|host| StoredTunerHost { info: host_info(host), allow_hw_transcoding: true, allow_fmp4_transcoding_container: false, allow_stream_sharing: true, fallback_max_streaming_bitrate: 30_000_000, enable_stream_looping: false, ignore_dts: true, read_at_native_framerate: false, import_favorites_only: false }).collect();
    let mut stored = dashboard::section("livetv", &laravel::config().section::<Server>()).await?;
    stored["TunerHosts"] = serde_json::to_value(hosts)?;
    dashboard::save("livetv", &stored).await
}

/// Writes the guide providers into `livetv.json`'s `ListingProviders`, where the dashboard lists them from.
async fn store_listing_providers() -> laravel::Result<()> {
    let providers: Vec<ListingsProviderInfo> = ListingProvider::query().get().await?.into_iter().map(|p| ListingsProviderInfo { id: p.id.simple().to_string(), kind: p.kind, path: p.path }).collect();
    let mut stored = dashboard::section("livetv", laravel::config().section::<Server>()).await?;
    stored["ListingProviders"] = serde_json::to_value(providers)?;
    dashboard::save("livetv", &stored).await
}

/// `DELETE /live_tv/tuner_hosts?id=`: its channels and their programmes go with it.
pub async fn destroy_tuner_host(Authenticated(me): Authenticated<User>, Query(q): Query<Target>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    TunerHost::find(uuid(q.id.as_deref())?).await?.or_abort(404)?.delete().await?;
    store_tuner_hosts().await?;
    refresh_guide().await;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /live_tv/tuner_hosts/types`
pub async fn tuner_types(Authenticated(_): Authenticated<User>) -> Json<[TunerType; 2]> {
    Json([TunerType { name: "M3U Tuner", id: "m3u" }, TunerType { name: "HD Homerun", id: "hdhomerun" }])
}

/// `GET /live_tv/tuners/discover`: no tuner is found on its own; the admin adds them by URL.
pub async fn discover(Authenticated(_): Authenticated<User>) -> Json<Vec<TunerHostInfo>> {
    Json(Vec::new())
}

/// `POST /live_tv/tuners/{id}/reset`: nothing is held per tuner, so there is nothing to reset.
pub async fn reset_tuner(Authenticated(me): Authenticated<User>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /live_tv/listing_providers`: an XMLTV guide by URL or by path on the media disk.
pub async fn store_listing_provider(Authenticated(me): Authenticated<User>, request: Request) -> laravel::Result<Json<ListingsProviderInfo>> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let info: ListingsProviderInfo = request.parse()?;
    if info.kind != "xmltv" || info.path.is_empty() || info.path.split('/').any(|s| s == "..") {
        return Err(laravel::abort(400));
    }
    let provider = create!(ListingProvider { kind: info.kind, path: info.path, channels: db::Json(Vec::new()) }).await?;
    store_listing_providers().await?;
    refresh_guide().await;
    Ok(Json(ListingsProviderInfo { id: provider.id.simple().to_string(), kind: provider.kind, path: provider.path }))
}

/// `DELETE /live_tv/listing_providers?id=`
pub async fn destroy_listing_provider(Authenticated(me): Authenticated<User>, Query(q): Query<Target>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    ListingProvider::find(uuid(q.id.as_deref())?).await?.or_abort(404)?.delete().await?;
    store_listing_providers().await?;
    refresh_guide().await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize)]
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
pub async fn map_channel(Authenticated(me): Authenticated<User>, server: Section<Server>, request: Request) -> laravel::Result<Response> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let body: MapChannel = request.parse()?;
    ListingProvider::find(uuid(Some(&body.provider_id))?).await?.or_abort(404)?;
    let mut channel = Channel::find(uuid(Some(&body.tuner_channel_id))?).await?.or_abort(404)?;
    update!(channel { guide_id: Some(body.provider_channel_id) }).await?;
    let view = channel_view(std::slice::from_ref(&channel), &server.id, None).await?;
    let programs = ProgramView::of(&server.id, view.airing.values(), true).await?;
    Ok(programs.scope(|| view.scope(|| Json(&channel).into_response())))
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
pub async fn channels(Authenticated(me): Authenticated<User>, Query(page): Query<Paging>, Query(q): Query<ChannelQuery>, server: Section<Server>) -> laravel::Result<Response> {
    channel_page(&me, page.start_index.unwrap_or(0), page.limit, q.is_favorite, &server.id).await
}

/// The channels as `/live_tv/channels` and `/items?IncludeItemTypes=TvChannel` list them, after the live TV access check.
pub(crate) async fn channel_page(me: &User, start_index: u64, limit: Option<u64>, is_favorite: Option<bool>, server_id: &str) -> laravel::Result<Response> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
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
pub async fn paged(page: Vec<Channel>, total_record_count: u64, start_index: u64, me: &User, server_id: &str) -> laravel::Result<Response> {
    let view = channel_view(&page, server_id, Some(me)).await?;
    let programs = ProgramView::of(server_id, view.airing.values(), true).await?;
    Ok(programs.scope(|| view.scope(|| Json(Paged { items: page, total_record_count, start_index }).into_response())))
}

/// LiveTvChannel.cs:108-116: channels without a number first, then by number, then by name.
fn sort_name(channel: &Channel) -> String {
    match channel.number.as_deref().and_then(|n| n.parse::<f64>().ok()) {
        Some(n) => format!("{n:016.5}-{}", channel.name),
        None => format!("{}-{}", channel.number.as_deref().unwrap_or_default(), channel.name),
    }
}

#[laravel::query]
pub struct ChannelQuery {
    is_favorite: Option<bool>,
}

/// `GET /channels/{id}/features` and `/items`: no channel plugin is installed, so no id names a channel; Jellyfin's null channel is an ArgumentException, a 400.
pub async fn not_a_channel(Authenticated(_): Authenticated<User>) -> laravel::Result<StatusCode> {
    Err(laravel::abort(400))
}

/// `GET /live_tv/channels/{id}`: a channel, else the library item of that id as Jellyfin's `GetItemById` finds it.
pub async fn channel(Authenticated(me): Authenticated<User>, Params(id): Params<String>, server: Section<Server>, request: Request) -> laravel::Result<Response> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let Some(channel) = Channel::find(uuid(Some(&id))?).await? else {
        return Ok(Response::new(items::show(Authenticated(me), Params(id), server, request).await?));
    };
    one(&channel, &me, &server.id).await
}

/// One channel with its programme on air, as `/live_tv/channels/{id}` and `/items/{id}` answer it.
pub async fn one(channel: &Channel, me: &User, server_id: &str) -> laravel::Result<Response> {
    let view = ChannelView { detail: true, ..channel_view(std::slice::from_ref(channel), server_id, Some(me)).await? };
    let programs = ProgramView::of(server_id, view.airing.values(), true).await?;
    Ok(programs.scope(|| view.scope(|| Json(channel).into_response())))
}

/// `GET /live_tv/programs`: the programmes matching the filters, by start.
pub async fn programs(Authenticated(me): Authenticated<User>, Query(q): Query<ProgramQuery>, server: Section<Server>) -> laravel::Result<Response> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    list(q, &server.id).await
}

/// `POST /live_tv/programs`: the same filters as the body, in Jellyfin's PascalCase; a list is read as a comma-separated one.
pub async fn search_programs(Authenticated(me): Authenticated<User>, server: Section<Server>, request: Request) -> laravel::Result<Response> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let body: ProgramSearch = request.parse()?;
    list(body.into(), &server.id).await
}

async fn list(q: ProgramQuery, server_id: &str) -> laravel::Result<Response> {
    let now = laravel::now().timestamp();
    let mut base = Program::query();
    if let Some(ids) = &q.channel_ids {
        let ids: Vec<Uuid> = ids.split(',').filter_map(resources::parse_id).collect();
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
    let genres = q.genres.as_deref().unwrap_or_default().split(',').map(str::trim).filter(|g| !g.is_empty()).map(|g| db::col("categories").contains(format!("\"{g}\"")));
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
    let counted = base.clone();
    let start_index = q.start_index.unwrap_or(0);
    let desc = q.sort_order.as_deref() == Some("Descending");
    let mut fields: Vec<&str> = q.sort_by.as_deref().unwrap_or_default().split(',').map(str::trim).filter(|f| matches!(*f, "StartDate" | "Name")).collect();
    if fields.is_empty() {
        fields.push("StartDate");
    }
    let mut ordered = base;
    for field in fields {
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
    let total_record_count = if q.enable_total_record_count == Some(false) { start_index + programs.len() as u64 } else { super::listing::total(&counted, start_index, q.limit, programs.len()).await? };
    let hide_genres = !q.fields.as_deref().unwrap_or_default().split(',').any(|f| f.trim().eq_ignore_ascii_case("Genres"));
    let view = ProgramView::of(server_id, &programs, hide_genres).await?;
    Ok(view.scope(|| Json(Paged { items: programs, total_record_count, start_index }).into_response()))
}

/// `GET /live_tv/programs/recommended`: the programmes on now or coming up, by start.
pub async fn recommended(Authenticated(me): Authenticated<User>, Query(q): Query<ProgramQuery>, server: Section<Server>) -> laravel::Result<Response> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    list(q, &server.id).await
}

/// `GET /live_tv/programs/{id}`: a programme, else the library item of that id as Jellyfin's `GetItemById` finds it.
pub async fn program(Authenticated(me): Authenticated<User>, Params(id): Params<String>, server: Section<Server>, request: Request) -> laravel::Result<Response> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let Some(program) = Program::find(uuid(Some(&id))?).await? else {
        return Ok(Response::new(items::show(Authenticated(me), Params(id), server, request).await?));
    };
    one_program(&program, &me, &server.id).await
}

/// One programme with its channel's name, as `/live_tv/programs/{id}` and `/items/{id}` answer it.
pub(crate) async fn one_program(program: &Program, me: &User, server_id: &str) -> laravel::Result<Response> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let mut view = ProgramView::of(server_id, [program], false).await?;
    view.channel_names = Some(Channel::find(program.channel_id).await?.map(|c| (c.id, c.name)).into_iter().collect());
    Ok(view.scope(|| Json(program).into_response()))
}

/// `POST /live_streams/open`: the channel named by `ItemId` as a media source that plays through its stream file.
pub async fn open_stream(Authenticated(_): Authenticated<User>, request: Request) -> laravel::Result<Json<LiveStreamResponse>> {
    let body: OpenStream = request.parse()?;
    let channel = Channel::find(uuid(body.item_id.as_deref())?).await?.or_abort(404)?;
    let token = auth::token(&request, crate::jellyfin::api::dashboard::legacy_authorization().await?).unwrap_or_default();
    Ok(Json(LiveStreamResponse { media_source: media_source(&channel, &token) }))
}

/// `POST /live_streams/close`: stops the channel's live encode; its next viewer starts a new one.
pub async fn close_stream(Authenticated(_): Authenticated<User>, Query(close): Query<CloseStream>) -> StatusCode {
    if let Some(id) = close.live_stream_id.as_deref().and_then(resources::parse_id) {
        hls::stop(id);
    }
    StatusCode::NO_CONTENT
}

/// `GET /live_streams/media_info?liveStreamId=`: the media source of an open stream (its id is the channel's).
pub async fn stream_info(Authenticated(_): Authenticated<User>, Query(q): Query<CloseStream>, request: Request) -> laravel::Result<Json<LiveStreamResponse>> {
    let channel = find_channel(q.live_stream_id.as_deref().unwrap_or_default()).await?.or_abort(404)?;
    let token = auth::token(&request, crate::jellyfin::api::dashboard::legacy_authorization().await?).unwrap_or_default();
    Ok(Json(LiveStreamResponse { media_source: media_source(&channel, &token) }))
}

/// `GET /videos/{id}/{master,main,live}.m3u8`: a channel plays live through `live_tv::hls`; anything else goes to `playback::playlist`.
pub async fn playlist(Params(id): Params<String>, output: Query<crate::hls::Output>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<Response> {
    let Some(channel) = find_channel(&id).await? else {
        return playback::playlist(Params(id), output, transcoding, request).await;
    };
    let query = request.uri().query().unwrap_or_default().to_owned();
    let body = if request.uri().path().ends_with("/master.m3u8") {
        format!("#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=8160000,CODECS=\"avc1.640028,mp4a.40.2\"\nlive.m3u8?{query}\n")
    } else {
        hls::playlist(&channel, &query).await?
    };
    Ok(body.with_header("content-type", "application/vnd.apple.mpegurl"))
}

/// `GET /videos/{id}/hls/live/{n}.ts`: a live segment; other HLS segments go to `playback::segment`.
pub async fn segment(Params((id, playlist, segment)): Params<(String, String, String)>, output: Query<crate::hls::Output>, transcoding: Section<Transcoding>) -> laravel::Result<Response> {
    if playlist == "live" {
        if let Some(channel) = find_channel(&id).await? {
            let n: u32 = segment.trim_end_matches(".ts").parse().ok().or_abort(404)?;
            return Ok(hls::segment(channel.id, n)?.with_header("content-type", "video/mp2t"));
        }
    }
    playback::segment(Params((id, playlist, segment)), output, transcoding).await
}

async fn find_channel(id: &str) -> laravel::Result<Option<Channel>> {
    match resources::parse_id(id) {
        Some(id) => Channel::find(id).await,
        None => Ok(None),
    }
}

/// `GET /live_tv/live_stream_files/{id}/{file}`: the tuner's own stream, reached by a redirect.
/// shortcut: the stream id is the channel id and the tuner is not proxied, so clients fetch it from the tuner directly.
pub async fn stream_file(Params((id, _file)): Params<(String, String)>) -> laravel::Result<Redirect> {
    let channel = Channel::find(uuid(Some(&id))?).await?.or_abort(404)?;
    Ok(Redirect::to(channel.stream_url))
}

/// `GET|POST /items/{id}/playback_info`: a channel answers with its stream; anything else goes to `playback::info`.
pub async fn playback_info(user: Authenticated<User>, Params(id): Params<String>, Query(choice): Query<playback::StreamChoice>, request: Request) -> laravel::Result<Response> {
    let Some(channel) = find_channel(&id).await? else {
        return Ok(playback::info(user, Params(id), Query(choice), request).await?.into_response());
    };
    let token = auth::token(&request, crate::jellyfin::api::dashboard::legacy_authorization().await?).unwrap_or_default();
    Ok(Json(LivePlayback { media_sources: vec![media_source(&channel, &token)], play_session_id: laravel::str::random(32) }).into_response())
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
