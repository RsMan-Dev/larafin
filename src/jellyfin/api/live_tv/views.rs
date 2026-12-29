//! The channel and programme shapes of the Live TV responses, as Jellyfin writes them.

use std::collections::{HashMap, HashSet};

use laravel::str::Uuid;
use larafin_macros::serialize_extension;
use serde::Serialize;

use crate::jellyfin::scoped::Scope;
use crate::jellyfin::api::browse::name_user_data;
use crate::jellyfin::api::live_tv::logo_tag;
use crate::jellyfin::item_attributes::ticks_text;
use crate::jellyfin::base_item::{BaseItem, extends};
use larafin_media_source::{MediaAttachmentJson, MediaStreamJson};
use crate::jellyfin::resources::{ChapterJson, UserDataResource};
use crate::models::{Channel, Program, SeriesTimer, Text, Timer};

/// What a channel response knows beyond the channels: the server, the favorites of the user (`None` without one), the programmes on air.
#[derive(Default)]
pub struct ChannelView {
    pub(crate) server_id: String,
    pub(crate) favorites: Option<HashSet<String>>,
    /// By channel id, the rating of the user: `true` liked, `false` disliked.
    pub(crate) likes: HashMap<String, bool>,
    pub(crate) airing: HashMap<Uuid, Program>,
    /// The channel of `GET /LiveTv/Channels/{id}`, which shows its detail; a list does not.
    pub(crate) detail: bool,
}

impl ChannelView {
    pub fn visible(&self, key: &str) -> bool {
        key != "Detail" || self.detail
    }
}

type TimerStatus = (Option<String>, Option<String>, Option<String>);

/// What a programme response knows beyond the programmes: the server, and the timers that record them.
#[derive(Default)]
pub struct ProgramView {
    pub server_id: String,
    /// By programme id: the timer id, the series timer id and the status a timer shows.
    pub timers: HashMap<Uuid, TimerStatus>,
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
#[derive(Default, Serialize, schemars::JsonSchema)]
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
    chapters: Vec<ChapterJson>,
    media_streams: Vec<MediaStreamJson>,
    locked_fields: Vec<String>,
    provider_ids: HashMap<&'static str, &'static str>,
    can_delete: bool,
    can_download: bool,
    lock_data: bool,
    play_access: &'static str,
    enable_media_source_display: bool,
    local_trailer_count: u32,
    special_feature_count: u32,
    date_created: String,
    display_preferences_id: &'static str,
    parent_id: String,
    etag: String,
    media_sources: [PlaceholderSource; 1],
}

/// The placeholder source Jellyfin lists for a channel before it is played; the fields left at their defaults are the false flags and empty lists.
#[derive(Default, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
struct PlaceholderSource {
    protocol: &'static str,
    id: String,
    #[serde(rename = "Type")]
    kind: &'static str,
    name: String,
    supports_transcoding: bool,
    supports_direct_stream: bool,
    supports_direct_play: bool,
    is_infinite_stream: bool,
    supports_probing: bool,
    media_streams: [MediaStreamJson; 0],
    media_attachments: [MediaAttachmentJson; 0],
    formats: [String; 0],
    required_http_headers: HashMap<&'static str, &'static str>,
    transcoding_sub_protocol: &'static str,
    is_remote: bool,
    read_at_native_framerate: bool,
    ignore_dts: bool,
    ignore_index: bool,
    gen_pts_input: bool,
    use_most_compatible_transcoding_profile: bool,
    requires_opening: bool,
    requires_closing: bool,
    requires_looping: bool,
    has_segments: bool,
}

#[serialize_extension(view = ChannelView, model = Channel, rename_all = "PascalCase", transform = crate::jellyfin::base_item::Kinds("Channel"), clone)]
impl ChannelResource {
    /// A channel is remote and has only its logo, as Jellyfin's `LiveTvChannel`; the user's data only with a user.
    #[append(extends)]
    fn base(&self, view: &ChannelView) -> BaseItem<'_> {
        let id = self.id.simple().to_string();
        let user_data = view.favorites.as_ref().map(|favorites| UserDataResource {
            key: self.id.hyphenated().to_string(), likes: view.likes.get(&id).copied(), ..name_user_data("TvChannel", &self.name, &id, favorites.contains(&id))
        });
        let image_tags = self.logo.iter().map(|logo| (Text::borrowed("Primary"), logo_tag(logo))).collect();
        BaseItem { location_type: Some("Remote"), image_tags: Some(image_tags), user_data, ..BaseItem::new("TvChannel", id, self.name.as_str(), view.server_id.clone(), "Video") }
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
    fn current_program(&self, view: &ChannelView) -> Option<ProgramResource> {
        view.airing.get(&self.id).cloned().map(ProgramResource)
    }

    #[append(when = "Detail", flatten)]
    fn detail(&self) -> ChannelDetail {
        let id = self.id.simple().to_string();
        ChannelDetail {
            sort_name: format!("-{}", self.name),
            tags: self.group_title.iter().cloned().collect(),
            provider_ids: HashMap::from([("ExternalServiceId", "Emby")]),
            play_access: "Full",
            enable_media_source_display: true,
            date_created: ticks_text(&self.created_at),
            // Jellyfin's MD5 of its channel type name, the id of the channel's display preferences.
            display_preferences_id: "b5f10d1557c81848cb2d3b2fda19134d",
            parent_id: crate::jellyfin::name_id::name_id("UserView", "livetv").simple().to_string(),
            etag: crate::jellyfin::name_id::etag(&self.updated_at.to_string()),
            media_sources: [PlaceholderSource {
                protocol: "File",
                id,
                kind: "Placeholder",
                name: self.name.clone(),
                supports_transcoding: true,
                supports_direct_stream: true,
                supports_direct_play: true,
                is_infinite_stream: true,
                supports_probing: true,
                transcoding_sub_protocol: "http",
                ..Default::default()
            }],
            ..Default::default()
        }
    }
}

#[serialize_extension(view = ProgramView, model = Program, rename_all = "PascalCase", transform = crate::jellyfin::base_item::Kinds("Program"), clone)]
impl ProgramResource {
    /// The key Jellyfin gives a programme's placeholder user data: its title and episode title, with no separator.
    #[append(extends)]
    fn base(&self, view: &ProgramView) -> BaseItem<'_> {
        let user_data = UserDataResource {
            key: format!("Program-{}{}", self.title, self.episode_title.as_deref().unwrap_or_default()),
            ..name_user_data("Program", &self.title, &self.id.simple().to_string(), false)
        };
        let media_type = if view.channel_names.is_some() { "Video" } else { "Unknown" };
        let tags = [("Primary", &self.image_url), ("Thumb", &self.thumb_image_url), ("Logo", &self.logo_image_url)];
        let image_tags = tags.into_iter().filter_map(|(kind, url)| Some((Text::borrowed(kind), logo_tag(url.as_deref()?)))).collect();
        BaseItem { channel_id: Some(self.channel_id.simple().to_string()), image_tags: Some(image_tags), backdrop_image_tags: Some(self.backdrop_image_url.as_deref().map(logo_tag).into_iter().collect()), user_data: Some(user_data),
            ..BaseItem::new("Program", self.id.simple().to_string(), self.title.as_str(), view.server_id.clone(), media_type) }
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
    fn date_created(&self) -> Option<String> {
        self.created_at.as_ref().map(ticks_text)
    }

    #[append(when, rename = "CommunityRating")]
    fn star_rating(&self) -> Option<f64> {
        self.community_rating
    }

    #[append(when)]
    fn genres(&self) -> Vec<String> {
        self.categories.0.clone()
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
