//! An item's JSON as Jellyfin writes it: its columns, and the accessors a request's `Fields` show, written by `ItemJson`, which `#[serialize_extension]` generates.
use std::collections::{BTreeMap, HashMap, HashSet};

use laravel::str::Uuid;
use laravel::time::Timestamp;

use serde::{Serialize, Serializer};

use larafin_localization::two_letter;
use crate::jellyfin::api::recordings::Live;
use crate::jellyfin::api::trickplay;
use crate::jellyfin::resources::{self, ArtistRef, ChapterJson, ExternalUrl, PersonRef, UserDataResource};
use larafin_media_source::{MediaSourceJson, MediaStreamJson};
use crate::jellyfin::shape::Shape;
use crate::jellyfin::base_item::{BaseItem, Id};
use crate::models::{ImageRef, Item, PhotoInfo, Text, UserConfiguration, UserItem};
use larafin_macros::serialize_extension;

/// What a response shows of its items: the request's shape, and what the accessors read once per request.
#[derive(Default)]
pub struct ItemView {
    pub shape: Shape,
    pub server_id: String,
    /// The server's UI culture, which labels the streams; set when `MediaSources` or `MediaStreams` are shown.
    pub culture: String,
    pub config: UserConfiguration,
    /// The music artists the page names, with their ids.
    pub artists: HashMap<String, Uuid>,
    /// The items the user may delete, for `CanDelete`.
    pub deletable: HashSet<Uuid>,
    /// Whether `listing::view` counted the episodes of the page's series and seasons.
    pub counted: bool,
    /// An item detail, which lists its sources itself: its streams carry the user's subtitle scores as theirs do.
    pub detail: bool,
    /// Latest's grouped series: the new episodes each one stands for, shown as its ChildCount.
    pub grouped: HashMap<Uuid, u64>,
    /// An artist's songs and albums, shown by `GET /artists/{name}` as Jellyfin counts them.
    pub artist_counts: HashMap<Uuid, (u64, u64)>,
    /// A music artist's tracks' run time in ticks, shown by `GET /artists` as Jellyfin sums it.
    pub artist_run_ticks: HashMap<Uuid, i64>,
    /// The user is an administrator: `Path` is shown.
    pub admin: bool,
    /// The page's items whose file a recording is still writing, with what Jellyfin shows of the recording.
    pub live: HashMap<Uuid, Live>,
}

impl ItemView {
    pub fn visible(&self, key: &str) -> bool {
        let shape = &self.shape;
        match key {
            "ImageTags" => shape.images(),
            "BackdropImageTags" => shape.image_limit("Backdrop") > 0,
            "UserData" => shape.user_data(),
            "GenreItems" => shape.has("Genres"),
            "LockData" | "LockedFields" => shape.has("Settings"),
            "SortName" | "OriginalTitle" | "Overview" | "Taglines" | "Genres" | "Tags" | "Studios" | "ProviderIds" | "DateCreated" | "ParentId"
            | "SeriesStudio" | "People" | "Trickplay" | "PrimaryImageAspectRatio" | "Width" | "Height" | "IsHD" | "CanDelete" | "MediaSources"
            | "MediaStreams" | "Chapters" | "CanDownload" | "PlayAccess" | "DisplayPreferencesId" | "EnableMediaSourceDisplay" | "Etag"
            | "LocalTrailerCount" | "SpecialFeatureCount" | "ExternalUrls" | "RemoteTrailers" | "ProductionLocations" | "RecursiveItemCount"
            | "DateLastMediaAdded" | "MediaSourceCount" => shape.has(key),
            _ => true,
        }
    }
}

/// The format of Jellyfin's dates: seven decimals and `Z`, as `ticks_time` and `ticks_text` write them.
const TICKS: &str = "%Y-%m-%dT%H:%M:%S%.7fZ";

/// An instant as Jellyfin writes it, with seven decimals.
pub(crate) fn ticks_time<S: Serializer>(time: &Timestamp, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(&time.strftime(TICKS))
}

/// An instant as the appended dates write it, in the same format as `ticks_time`.
pub(crate) fn ticks_text(time: &Timestamp) -> String {
    time.strftime(TICKS).to_string()
}

/// A name with its id, as `NameId` writes it.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct NameRef<'a> {
    name: Text<'a>,
    id: Id<'a>,
}

/// The images an item shows of its series.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ParentImages<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    series_primary_image_tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_backdrop_item_id: Option<Id<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_backdrop_image_tags: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_logo_item_id: Option<Id<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_logo_image_tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_thumb_item_id: Option<Id<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    parent_thumb_image_tag: Option<String>,
}

#[serialize_extension(view = ItemView, rename_all = "PascalCase", transform = crate::jellyfin::base_item::Kinds("Item"))]
impl Item {
    /// A file still being recorded is a `Recording`, named after its series, as Jellyfin's `BaseItemDto` shows it.
    fn json_type(&self, view: &ItemView) -> &str {
        if view.live.contains_key(&self.id) { "Recording" } else { &self.kind }
    }

    fn json_name(&self, view: &ItemView) -> &str {
        match self.series_name() {
            Some(series) if view.live.contains_key(&self.id) => series,
            _ => &self.name,
        }
    }

    /// The recording's timer, dates and flags, as Jellyfin's `AddInfoToRecordingDto`.
    #[append(flatten)]
    fn recording(&self, view: &ItemView) -> Option<Live> {
        view.live.get(&self.id).cloned()
    }

    /// `#[model]` already names a function after each column, hence `json_`.
    #[append(when, rename = "SortName")]
    fn json_sort_name(&self) -> &str {
        &self.sort_name
    }

    #[append(when, rename = "OriginalTitle")]
    fn json_original_title(&self) -> Option<&String> {
        self.original_title.as_ref()
    }

    #[append(when, rename = "Overview")]
    fn json_overview(&self) -> Option<&String> {
        self.overview.as_ref()
    }

    #[append(when)]
    fn date_created(&self) -> String {
        self.created_at.strftime("%Y-%m-%dT%H:%M:%S%.7fZ").to_string()
    }

    /// A photo's premiere is its taken moment, as its `DateCreated`; other items show the day at midnight UTC.
    #[append(when, rename = "PremiereDate")]
    fn json_premiere_date(&self) -> Option<String> {
        let date = self.premiere_date.as_ref()?;
        Some(if self.kind == "Photo" { self.date_created() } else { format!("{date}T00:00:00.0000000Z") })
    }

    #[append(when)]
    fn can_delete(&self, view: &ItemView) -> bool {
        view.deletable.contains(&self.id)
    }

    #[append(when)]
    fn play_access(&self) -> &'static str {
        "Full"
    }

    #[append(when)]
    fn enable_media_source_display(&self) -> bool {
        true
    }

    #[append(when, rename = "LockData")]
    fn json_lock_data(&self) -> bool {
        self.lock_data
    }

    #[append(when, rename = "LockedFields")]
    fn json_locked_fields(&self) -> &[String] {
        self.locked_fields.as_deref().map_or(&[], |f| f.as_slice())
    }

    #[append(when, rename = "RemoteTrailers")]
    fn json_remote_trailers(&self, view: &ItemView) -> Vec<crate::models::Trailer> {
        let mut trailers = self.remote_trailers.as_deref().map_or(vec![], |t| t.to_vec());
        // Stable sort: the user's language first, the rest keeps TMDB's order.
        let language = view.config.audio_language_preference.as_deref().and_then(two_letter).or_else(|| (!view.culture.is_empty()).then(|| view.culture.chars().take(2).collect()));
        if let Some(language) = language {
            trailers.sort_by_key(|t| t.language.as_deref() != Some(language.as_str()));
        }
        trailers
    }

    fn leaf(&self) -> bool {
        crate::jellyfin::api::listing::leaf(self)
    }

    fn series_row(&self) -> Option<&Item> {
        self.series.try_loaded().and_then(Option::as_ref)
    }

    fn season(&self) -> Option<&Item> {
        self.parent.try_loaded().and_then(Option::as_ref).filter(|_| self.kind == "Episode")
    }

    fn album_row(&self) -> Option<&Item> {
        self.parent.try_loaded().and_then(Option::as_ref).filter(|_| self.kind == "Audio")
    }

    /// A track's album, or a photo's folder album: Jellyfin names both, a home video's neither.
    fn named_album(&self) -> Option<&Item> {
        self.album_row().or_else(|| self.parent.try_loaded().and_then(Option::as_ref).filter(|p| self.kind == "Photo" && p.kind == "PhotoAlbum"))
    }

    fn owner_row(&self) -> Option<&Item> {
        self.owner.try_loaded().and_then(Option::as_ref)
    }

    /// A season's or an episode's series, a track's album: what its user data key and track choices are built from.
    fn key_parent(&self) -> Option<&Item> {
        self.series_row().or_else(|| self.album_row())
    }

    /// The episodes of a series or a season, and how many of them the user played.
    pub(crate) fn episode_progress(&self, view: &ItemView) -> Option<(u64, u64)> {
        match self.kind.as_str() {
            "Series" if view.counted => Some((self.episodes.count(), self.played_episodes.count())),
            "Season" if view.counted => Some((self.season_episodes.count(), self.played_children.count())),
            _ => None,
        }
    }

    fn user_row(&self) -> Option<&UserItem> {
        self.user_data.try_loaded().and_then(Option::as_ref)
    }

    fn video(&self) -> Option<&crate::models::MediaStream> {
        self.media_data().and_then(|m| m.streams.iter().find(|s| s.kind == "Video"))
    }

    #[append(when)]
    pub fn etag(&self) -> String {
        crate::jellyfin::name_id::etag(&self.updated_at.to_string())
    }

    #[append]
    pub fn is_folder(&self) -> bool {
        !self.leaf()
    }

    #[append(when)]
    pub fn taglines(&self) -> Vec<&String> {
        self.tagline.iter().collect()
    }

    #[append]
    pub fn run_time_ticks(&self, view: &ItemView) -> Option<i64> {
        if self.kind == "MusicArtist" {
            return Some(view.artist_run_ticks.get(&self.id).copied().unwrap_or(0));
        }
        if view.live.contains_key(&self.id) {
            return None;
        }
        resources::run_time_ticks(self)
    }

    #[append]
    pub fn cumulative_run_time_ticks(&self) -> Option<i64> {
        (self.kind == "MusicArtist").then_some(0)
    }

    /// An episode's or a season's is its series'.
    #[append(rename = "OriginalLanguage")]
    pub fn spoken_language(&self) -> Option<&String> {
        match self.kind.as_str() {
            "Episode" | "Season" => self.series_row().and_then(|s| s.original_language.as_ref()),
            _ => self.original_language.as_ref(),
        }
    }

    fn genres_in_order(&self) -> Vec<&laravel::model::Joined<crate::models::Genre, crate::models::ItemGenre>> {
        let mut genres: Vec<_> = self.genres.try_loaded().into_iter().flatten().collect();
        genres.sort_by_key(|g| g.join.position);
        genres
    }

    #[append(when, rename = "Genres")]
    pub fn genre_names(&self) -> Vec<&String> {
        self.genres_in_order().into_iter().map(|g| &g.name).collect()
    }

    #[append(when)]
    pub fn genre_items(&self) -> Vec<NameRef<'_>> {
        self.genres_in_order().into_iter().map(|g| NameRef { name: Text::borrowed(&g.name), id: Id::from(g.id) }).collect()
    }

    #[append(when, rename = "Tags")]
    pub fn tag_names(&self) -> Vec<Text<'_>> {
        self.tags.as_ref().map_or_else(Vec::new, |tags| tags.borrow(|v| v.iter().map(|s| Text::borrowed(s)).collect()))
    }

    #[append(when, rename = "Studios")]
    pub fn studio_refs(&self) -> Vec<NameRef<'_>> {
        let names: Vec<Text<'_>> = self.studios.as_ref().map_or_else(Vec::new, |studios| studios.borrow(|v| v.iter().map(|s| Text::borrowed(s)).collect()));
        names.into_iter().map(|name| NameRef { id: resources::studio_id(&name).into(), name }).collect()
    }

    #[append(when, rename = "ProviderIds")]
    pub fn provider_map(&self) -> BTreeMap<Text<'_>, Text<'_>> {
        self.provider_ids.as_ref().map_or_else(BTreeMap::new, |ids| ids.borrow(|m| m.iter().map(|(k, v)| (Text::borrowed(k), Text::borrowed(v))).collect()))
    }

    /// What sits at a library's top has its physical folder for parent, as Jellyfin's.
    #[append(when, rename = "ParentId")]
    pub fn parent_ref(&self) -> Option<Id<'_>> {
        let library = self.library.try_loaded().and_then(Option::as_ref);
        let physical = || library.and_then(|l| crate::jellyfin::api::listing::physical_parent(self, std::slice::from_ref(l)));
        self.parent_id.or_else(physical).or(self.library_id).map(Id::from)
    }

    #[append]
    pub fn series_name(&self) -> Option<&String> {
        self.series_row().map(|s| &s.name)
    }

    #[append(when)]
    pub fn series_studio(&self) -> Option<&str> {
        self.series_row().map(|s| s.studios.iter().flat_map(|v| v.iter()).next().map_or("", String::as_str))
    }

    #[append]
    pub fn season_id(&self) -> Option<Id<'_>> {
        self.season().map(|s| Id::from(s.id))
    }

    #[append]
    pub fn season_name(&self) -> Option<&String> {
        self.season().map(|s| &s.name)
    }

    #[append(flatten)]
    pub fn parent_images(&self, view: &ItemView) -> ParentImages<'_> {
        let series = self.series_row();
        let id = || series.map(|s| Id::from(s.id));
        let tags = series.map(|s| resources::parent_tags(s, &view.shape));
        let (backdrops, logo, thumb, primary) = tags.map_or((Vec::new(), None, None, None), |t| (t.backdrops, t.logo, t.thumb, t.primary));
        ParentImages {
            series_primary_image_tag: primary,
            parent_backdrop_item_id: id().filter(|_| !backdrops.is_empty()),
            parent_backdrop_image_tags: (!backdrops.is_empty()).then_some(backdrops),
            parent_logo_item_id: id().filter(|_| logo.is_some()),
            parent_logo_image_tag: logo,
            parent_thumb_item_id: id().filter(|_| thumb.is_some()),
            parent_thumb_image_tag: thumb,
        }
    }

    #[append(rename = "Path")]
    pub fn server_path(&self, view: &ItemView) -> Option<String> {
        (view.admin && (view.detail || view.shape.has("Path"))).then(|| resources::server_path(self)).flatten()
    }

    #[append(rename = "HasLyrics")]
    pub fn lyrics(&self) -> Option<bool> {
        (self.kind == "Audio").then_some(self.has_lyrics)
    }

    #[append(rename = "HasSubtitles")]
    pub fn subtitles(&self) -> Option<bool> {
        self.has_subtitles.then_some(true)
    }

    #[append]
    pub fn video_type(&self) -> Option<&'static str> {
        (self.media_type() == "Video").then(|| self.video_type_name())
    }

    #[append(when, rename = "People")]
    pub fn person_refs(&self, view: &ItemView) -> Vec<PersonRef> {
        resources::people(self, view.shape.image_limit("Primary") > 0)
    }

    /// What every item has, as Jellyfin's `BaseItemDto`: no item comes from a channel, so `ChannelId` is always null.
    #[append(extends)]
    pub fn base<'json>(&'json self, view: &'json ItemView) -> BaseItem<'json> {
        let (mut image_tags, mut backdrop_image_tags) = (BTreeMap::new(), Vec::new());
        let mut image_blur_hashes: BTreeMap<Text<'_>, BTreeMap<String, Text<'_>>> = BTreeMap::new();
        let limit = view.shape.image_limit("Backdrop");
        // Parsed once and kept: `PrimaryImageAspectRatio` reads the same images.
        let images: Vec<ImageRef<'_>> = self.images.as_ref().map_or_else(Vec::new, |images| images.iter().map(ImageRef::from).collect());
        for image in images {
            let kind = image.kind;
            if view.shape.image_limit(&kind) == 0 || (&*kind == "Backdrop" && backdrop_image_tags.len() >= limit) {
                continue;
            }
            let tag = image.tag.as_deref().map_or_else(|| resources::tag_of(&image.disk, &image.path, image.modified), str::to_owned);
            if let Some(hash) = image.blurhash {
                image_blur_hashes.entry(kind.clone()).or_default().insert(tag.clone(), hash);
            }
            if &*kind == "Backdrop" {
                backdrop_image_tags.push(tag);
            } else {
                image_tags.entry(kind).or_insert(tag);
            }
        }
        let image_tags = view.visible("ImageTags").then_some(image_tags);
        let backdrop_image_tags = view.visible("BackdropImageTags").then_some(backdrop_image_tags);
        let user_data = view.visible("UserData").then(|| self.user_data_resource(view));
        BaseItem { location_type: Some("FileSystem"), image_tags, backdrop_image_tags, image_blur_hashes, user_data, child_count: self.child_count(view),
            ..BaseItem::new(self.json_type(view), self.id, self.json_name(view), &view.server_id, self.media_type()) }
    }

    #[append(when)]
    pub fn trickplay(&self) -> Option<HashMap<String, HashMap<String, trickplay::TrickplayInfo>>> {
        // Keyed by media source, as Jellyfin does: one entry for each version that has thumbnails.
        let all: HashMap<_, _> = std::iter::once(self).chain(self.versions.try_loaded().into_iter().flatten())
            .filter_map(|i| trickplay::info(i.id, i.media_data())).flatten().collect();
        (!all.is_empty() || (self.leaf() && self.media_type() != "Audio")).then_some(all)
    }

    /// Asked for in a list, as Jellyfin writes it: only when the item has more or fewer than one version.
    #[append(when)]
    pub fn media_source_count(&self, view: &ItemView) -> Option<usize> {
        self.media_id?;
        let count = 1 + self.versions.try_loaded().map_or(0, |v| v.len());
        (!view.detail && view.visible("MediaSourceCount") && count != 1).then_some(count)
    }

    #[append(when)]
    pub fn primary_image_aspect_ratio(&self) -> Option<f64> {
        resources::image(self, "Primary", 0).and_then(|p| Some(p.width? as f64 / p.height? as f64))
    }

    pub fn media_type(&self) -> &'static str {
        match self.kind.as_str() {
            "Audio" | "AudioBook" => "Audio",
            "Movie" | "Episode" | "Video" | "Trailer" | "MusicVideo" => "Video",
            "Photo" => "Photo",
            "Book" => "Book",
            _ => "Unknown",
        }
    }

    pub fn user_data_resource(&self, view: &ItemView) -> UserDataResource {
        let mut data = UserDataResource::new(self.user_row(), self, self.key_parent());
        if let Some((total, played)) = self.episode_progress(view) {
            crate::jellyfin::api::listing::fill_progress(&mut data, total, total - played);
        }
        data
    }

    /// A photo's size is its primary image's, a video's the size of its video stream.
    fn frame(&self) -> Option<(Option<i64>, Option<i64>)> {
        if self.kind == "Photo" {
            resources::image(self, "Primary", 0).map(|p| (p.width, p.height))
        } else {
            self.video().map(|v| (v.width, v.height))
        }
    }

    #[append(when, rename = "Width")]
    pub fn frame_width(&self) -> Option<i64> {
        self.frame().and_then(|(w, _)| w)
    }

    #[append(when, rename = "Height")]
    pub fn frame_height(&self) -> Option<i64> {
        self.frame().and_then(|(_, h)| h)
    }

    #[append(when, rename = "IsHD")]
    pub fn is_hd(&self) -> Option<bool> {
        match self.kind.as_str() {
            "Photo" => self.frame().filter(|(w, h)| w.is_some() || h.is_some()).map(|(w, h)| w.unwrap_or(0) >= 1260 || h.unwrap_or(0) >= 700),
            _ => self.video().map(|v| v.width.unwrap_or(0) >= 1260),
        }
    }

    fn photo_info(&self) -> Option<&PhotoInfo> {
        self.photo.as_deref()
    }

    #[append(when, rename = "CameraMake")]
    pub fn camera_make_of(&self) -> Option<&String> {
        self.photo_info()?.camera_make.as_ref()
    }

    #[append(when, rename = "CameraModel")]
    pub fn camera_model_of(&self) -> Option<&String> {
        self.photo_info()?.camera_model.as_ref()
    }

    #[append(when, rename = "ExposureTime")]
    pub fn exposure_time_of(&self) -> Option<f64> {
        self.photo_info()?.exposure_time
    }

    #[append(when, rename = "FocalLength")]
    pub fn focal_length_of(&self) -> Option<f64> {
        self.photo_info()?.focal_length
    }

    #[append(when, rename = "IsoSpeedRating")]
    pub fn iso_speed_rating_of(&self) -> Option<u32> {
        self.photo_info()?.iso_speed_rating
    }

    #[append(when, rename = "Latitude")]
    pub fn latitude_of(&self) -> Option<f64> {
        self.photo_info()?.latitude
    }

    #[append(when, rename = "Longitude")]
    pub fn longitude_of(&self) -> Option<f64> {
        self.photo_info()?.longitude
    }

    #[append(when, rename = "Altitude")]
    pub fn altitude_of(&self) -> Option<f64> {
        self.photo_info()?.altitude
    }

    /// Jellyfin's `ImageOrientation`: the EXIF orientation (1 to 8) by its name.
    #[append(when, rename = "ImageOrientation")]
    pub fn image_orientation_of(&self) -> Option<&'static str> {
        const NAMES: [&str; 8] = ["TopLeft", "TopRight", "BottomRight", "BottomLeft", "LeftTop", "RightTop", "RightBottom", "LeftBottom"];
        NAMES.get(usize::from(self.photo_info()?.orientation?).checked_sub(1)?).copied()
    }

    /// The item's source and its versions', with the default tracks the user's settings pick.
    #[append(when)]
    pub fn media_sources(&self, view: &ItemView) -> Option<Vec<MediaSourceJson>> {
        self.media_id?;
        let versions = self.versions.try_loaded().into_iter().flatten();
        let mut sources: Vec<_> = std::iter::once(self).chain(versions).map(|i| resources::listed_media_source(i, &view.culture)).collect();
        crate::jellyfin::tracks::with(self, &view.config, self.user_row(), self.series_row().or_else(|| self.owner_row()), &mut sources);
        if view.admin {
            for (source, version) in sources.iter_mut().zip(std::iter::once(self).chain(self.versions.try_loaded().into_iter().flatten())) {
                source.path = resources::server_path(version);
            }
        }
        Some(sources)
    }

    /// The item's own source's streams: with the user's subtitle scores when the sources are shown, as they come from them.
    #[append(when)]
    pub fn media_streams(&self, view: &ItemView) -> Option<Vec<MediaStreamJson>> {
        let media = self.media_data()?;
        if self.media_id.is_none() || !(view.detail || view.visible("MediaSources")) {
            return Some(resources::media_streams(media, &view.culture));
        }
        let mut own = vec![resources::listed_media_source(self, &view.culture)];
        crate::jellyfin::tracks::with(self, &view.config, self.user_row(), self.series_row().or_else(|| self.owner_row()), &mut own);
        own.pop().map(|s| s.media_streams)
    }

    #[append(when)]
    pub fn chapters(&self) -> Vec<ChapterJson> {
        self.media_data().map_or_else(Vec::new, resources::chapters)
    }

    #[append(rename = "PartCount")]
    pub fn parts(&self) -> Option<usize> {
        self.part_count.filter(|&n| n > 1).map(|n| n as usize)
    }

    /// Jellyfin forbids downloading a file still being recorded, and says so in every response.
    #[append]
    pub fn can_download(&self, view: &ItemView) -> Option<bool> {
        let live = view.live.contains_key(&self.id);
        (live || view.visible("CanDownload")).then(|| self.leaf() && !live)
    }

    #[append(when)]
    pub fn display_preferences_id(&self) -> Id<'_> {
        Id::from(self.id)
    }

    #[append(rename = "Status")]
    pub fn series_status(&self) -> Option<&String> {
        self.status.as_ref().filter(|_| self.kind == "Series")
    }

    fn extras_of(&self, trailers: bool) -> u8 {
        let kinds = self.extras.try_loaded().into_iter().flatten().filter_map(|e| e.extra_type.as_deref());
        let counted = kinds.filter(|&kind| if trailers { kind == "Trailer" } else { kind != "Trailer" && crate::scan::extras::DISPLAYED.contains(&kind) });
        counted.count().min(u8::MAX as usize) as u8
    }

    #[append(when)]
    pub fn local_trailer_count(&self) -> u8 {
        self.extras_of(true)
    }

    #[append(when)]
    pub fn special_feature_count(&self) -> u8 {
        self.extras_of(false)
    }

    #[append(when)]
    pub fn external_urls(&self) -> Vec<ExternalUrl> {
        resources::external_urls(self)
    }

    #[append(when)]
    pub fn production_locations(&self) -> Option<[u8; 0]> {
        (self.kind == "Movie").then_some([])
    }

    pub fn child_count(&self, view: &ItemView) -> Option<u64> {
        if let Some(&count) = view.grouped.get(&self.id) {
            return Some(count);
        }
        if let Some(&(songs, albums)) = view.artist_counts.get(&self.id) {
            return Some(songs + albums);
        }
        (view.shape.has("ChildCount") && !self.leaf()).then(|| if self.kind == "BoxSet" { self.members.count() } else { self.children.count() })
    }

    #[append]
    pub fn song_count(&self, view: &ItemView) -> Option<u64> {
        view.artist_counts.get(&self.id).map(|c| c.0)
    }

    #[append]
    pub fn album_count(&self, view: &ItemView) -> Option<u64> {
        view.artist_counts.get(&self.id).map(|c| c.1)
    }

    #[append(when)]
    pub fn recursive_item_count(&self, view: &ItemView) -> Option<u64> {
        self.episode_progress(view).map(|(total, _)| total)
    }

    /// Jellyfin dates only a series' newest episode; its other folders keep the never-set date.
    #[append(when)]
    pub fn date_last_media_added(&self) -> Option<String> {
        let newest = || (self.kind == "Series").then(|| self.episodes.max(Item::created_at)).flatten();
        (!self.leaf()).then(|| newest().map_or_else(|| resources::NEVER.to_owned(), |at| at.to_string()))
    }

    /// Jellyfin gives a series its air days, an empty list when unknown.
    #[append]
    pub fn air_days(&self) -> Option<[u8; 0]> {
        (self.kind == "Series").then_some([])
    }

    #[append]
    pub fn album_normalization_gain(&self) -> Option<f32> {
        self.album_row().and_then(|a| a.normalization_gain).map(|gain| gain as f32)
    }

    /// `#[model]` already names a function `artists`, hence `artist_list`.
    #[append(rename = "Artists")]
    pub fn artist_list(&self) -> Option<&[String]> {
        Some(resources::artist_names(self)).filter(|names| !names.is_empty())
    }

    #[append]
    pub fn artist_items(&self, view: &ItemView) -> Option<Vec<ArtistRef>> {
        Some(resources::artist_refs(resources::artist_names(self), &view.artists)).filter(|refs| !refs.is_empty())
    }

    /// A track's album artists are its album's; an album's are its own.
    fn album_source(&self) -> Option<&Item> {
        if self.kind == "Audio" { self.album_row() } else { Some(self) }
    }

    #[append]
    pub fn album_artists(&self, view: &ItemView) -> Option<Vec<ArtistRef>> {
        let refs = self.album_source().map(|a| resources::artist_refs(resources::album_artist_names(a), &view.artists));
        refs.filter(|refs| !refs.is_empty())
    }

    #[append]
    pub fn album_artist(&self) -> Option<&String> {
        self.album_source().and_then(|a| resources::album_artist_names(a).first())
    }

    #[append(rename = "Album")]
    pub fn album_name(&self) -> Option<&String> {
        if self.kind == "MusicVideo" { self.album.as_ref() } else { self.named_album().map(|a| &a.name) }
    }

    #[append]
    pub fn album_id(&self) -> Option<Id<'_>> {
        self.named_album().map(|a| Id::from(a.id))
    }

    #[append]
    pub fn album_primary_image_tag(&self, view: &ItemView) -> Option<String> {
        self.album_row().and_then(|a| resources::parent_tags(a, &view.shape).primary)
    }
}
