//! Jellyfin's tables keyed by item (images, providers, streams, chapters, locks and the `Data` JSON), as the JSON we store.

use std::collections::{BTreeMap, HashMap, HashSet};

use laravel::db::{self, col};
use laravel::str::Uuid;

use crate::data::{DataRow, ItemData};
use crate::convert::{instant, media_rel, secs};
use crate::kinds::{IMAGE_TYPES, STREAM_TYPES};
use crate::tables::read;
use larafin_db::{Chapter, Image, MediaStream, Trailer};

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct ImageRow {
    ItemId: Uuid,
    ImageType: i64,
    Path: String,
    Blurhash: Option<Vec<u8>>,
    Width: i64,
    Height: i64,
    DateModified: Option<String>,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct ProviderRow {
    ItemId: Uuid,
    ProviderId: String,
    ProviderValue: String,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct StreamRow {
    ItemId: Uuid,
    StreamIndex: i64,
    StreamType: i64,
    Codec: Option<String>,
    Language: Option<String>,
    Title: Option<String>,
    IsDefault: bool,
    IsForced: bool,
    IsExternal: bool,
    IsHearingImpaired: Option<bool>,
    Channels: Option<i32>,
    ChannelLayout: Option<String>,
    BitRate: Option<i64>,
    BitDepth: Option<i32>,
    SampleRate: Option<i32>,
    Width: Option<i32>,
    Height: Option<i32>,
    AverageFrameRate: Option<f64>,
    RealFrameRate: Option<f64>,
    Profile: Option<String>,
    Level: Option<f64>,
    PixelFormat: Option<String>,
    ColorPrimaries: Option<String>,
    ColorSpace: Option<String>,
    ColorTransfer: Option<String>,
    AspectRatio: Option<String>,
    IsInterlaced: Option<bool>,
    Path: Option<String>,
    RefFrames: Option<i32>,
    TimeBase: Option<String>,
}

/// The Dolby Vision, HDR10+ and codec tag columns, read apart as the test fixture's older schema lacks them.
#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct DoviRow {
    ItemId: Uuid,
    StreamIndex: i64,
    DvVersionMajor: Option<i64>,
    DvVersionMinor: Option<i64>,
    DvProfile: Option<i64>,
    DvLevel: Option<i64>,
    RpuPresentFlag: Option<i64>,
    ElPresentFlag: Option<i64>,
    BlPresentFlag: Option<i64>,
    DvBlSignalCompatibilityId: Option<i64>,
    Hdr10PlusPresentFlag: Option<bool>,
    CodecTag: Option<String>,
}

#[allow(non_snake_case)]
#[derive(db::FromRow)]
struct ChapterRow {
    ItemId: Uuid,
    StartPositionTicks: i64,
    Name: Option<String>,
}

/// Jellyfin's tables keyed by item, already converted to the JSON we store.
pub(crate) struct Extra {
    pub(crate) images: HashMap<Uuid, Vec<Image>>,
    pub(crate) providers: HashMap<Uuid, BTreeMap<String, String>>,
    pub(crate) streams: HashMap<Uuid, Vec<MediaStream>>,
    pub(crate) chapters: HashMap<Uuid, Vec<Chapter>>,
    /// Series status (`Continuing`, `Ended`) that Jellyfin keeps in the item's `Data` JSON.
    pub(crate) statuses: HashMap<Uuid, String>,
    /// Remote trailers of movies and series, from the same `Data` JSON; items without any are absent.
    pub(crate) trailers: HashMap<Uuid, Vec<Trailer>>,
    /// A special's `AirsBeforeSeasonNumber`, `AirsAfterSeasonNumber` and `AirsBeforeEpisodeNumber`, also in `Data`.
    pub(crate) airs: HashMap<Uuid, [Option<i32>; 4]>,
    /// `OriginalLanguage`, a Jellyfin 12 column: empty when importing from 10.11.
    pub(crate) languages: HashMap<Uuid, String>,
    /// `IsLocked` items, and each item's locked `MetadataField` names (Jellyfin 12 only).
    pub(crate) locked: HashSet<Uuid>,
    pub(crate) locked_fields: HashMap<Uuid, Vec<String>>,
}

pub(crate) async fn extras() -> laravel::Result<Extra> {
    let images = group(read::<ImageRow>("BaseItemImageInfos").await?.iter().filter_map(|r| Some((r.ItemId, image(r)?))));
    let mut providers: HashMap<Uuid, BTreeMap<String, String>> = HashMap::new();
    for r in read::<ProviderRow>("BaseItemProviders").await? {
        providers.entry(r.ItemId).or_default().insert(r.ProviderId, r.ProviderValue);
    }
    let jellyfin = db::connection("jellyfin")?;
    let originals: HashSet<(Uuid, i64)> = if jellyfin.schema().has_column("MediaStreamInfos", "IsOriginal").await? {
        db::table("MediaStreamInfos").connection("jellyfin").select(["ItemId", "StreamIndex"]).filter(col("IsOriginal").eq(true)).get().await?.into_iter().collect()
    } else {
        HashSet::new()
    };
    let languages = if jellyfin.schema().has_column("BaseItems", "OriginalLanguage").await? {
        let rows: Vec<(Uuid, String)> = db::table("BaseItems").connection("jellyfin").select(["Id", "OriginalLanguage"]).filter(col("OriginalLanguage").is_not_null()).get().await?;
        rows.into_iter().collect()
    } else {
        HashMap::new()
    };
    let locked = if jellyfin.schema().has_column("BaseItems", "IsLocked").await? {
        let rows: Vec<Uuid> = db::table("BaseItems").connection("jellyfin").select(["Id"]).filter(col("IsLocked").eq(true)).get().await?;
        rows.into_iter().collect()
    } else {
        HashSet::new()
    };
    let mut locked_fields: HashMap<Uuid, Vec<String>> = HashMap::new();
    if jellyfin.schema().has_table("BaseItemMetadataFields").await? {
        let rows: Vec<(i64, Uuid)> = db::table("BaseItemMetadataFields").connection("jellyfin").select(["Id", "ItemId"]).get().await?;
        for (field, item) in rows {
            if let Some(name) = larafin_db::Item::LOCKABLE.get(field as usize) {
                locked_fields.entry(item).or_default().push(name.to_string());
            }
        }
    }
    // Without them a Dolby Vision 5 stream reads as SDR and is copied or encoded untouched, its colours wrong.
    let mut dovi: HashMap<(Uuid, i64), DoviRow> = if jellyfin.schema().has_column("MediaStreamInfos", "DvProfile").await? {
        let columns = ["ItemId", "StreamIndex", "DvVersionMajor", "DvVersionMinor", "DvProfile", "DvLevel", "RpuPresentFlag", "ElPresentFlag", "BlPresentFlag", "DvBlSignalCompatibilityId", "Hdr10PlusPresentFlag", "CodecTag"];
        let rows: Vec<DoviRow> = db::table("MediaStreamInfos").connection("jellyfin").select(columns).get().await?;
        rows.into_iter().map(|r| ((r.ItemId, r.StreamIndex), r)).collect()
    } else {
        HashMap::new()
    };
    let streams = db::table("MediaStreamInfos").connection("jellyfin").order_by("StreamIndex").get::<StreamRow>().await?;
    let streams = group(streams.into_iter().map(|s| {
        let key = (s.ItemId, s.StreamIndex);
        let mut stream = MediaStream { is_original: originals.contains(&key), ..stream(s) };
        if let Some(d) = dovi.remove(&key) {
            stream.dv_version_major = d.DvVersionMajor;
            stream.dv_version_minor = d.DvVersionMinor;
            stream.dv_profile = d.DvProfile;
            stream.dv_level = d.DvLevel;
            stream.rpu_present_flag = d.RpuPresentFlag;
            stream.el_present_flag = d.ElPresentFlag;
            stream.bl_present_flag = d.BlPresentFlag;
            stream.dv_bl_signal_compatibility_id = d.DvBlSignalCompatibilityId;
            stream.hdr10_plus_present_flag = d.Hdr10PlusPresentFlag;
            stream.codec_tag = d.CodecTag;
        }
        (key.0, stream)
    }));
    let chapters = db::table("Chapters").connection("jellyfin").order_by("ChapterIndex").get::<ChapterRow>().await?;
    let chapters = group(chapters.into_iter().map(|c| (c.ItemId, Chapter { start_seconds: secs(c.StartPositionTicks), name: c.Name, ..Default::default() })));
    let rows: Vec<DataRow> = db::table("BaseItems").connection("jellyfin").select(["Id", "Data"])
        .filter(db::any([col("Type").ends_with("TV.Series"), col("Type").ends_with("Movies.Movie"), col("Type").ends_with("TV.Episode")])).get().await?;
    let data: Vec<(Uuid, ItemData)> = rows.into_iter().map(|r| (r.Id, ItemData::parse(r.Data.as_deref()))).collect();
    let statuses = data.iter().filter_map(|(id, d)| Some((*id, d.status.clone()?))).collect();
    let trailers = data.iter().map(|(id, d)| (*id, d.trailers())).filter(|(_, t)| !t.is_empty()).collect();
    let airs = data.iter().map(|(id, d)| (*id, d.airs())).filter(|(_, a)| a.iter().any(Option::is_some)).collect();
    Ok(Extra { images, providers, streams, chapters, statuses, trailers, airs, languages, locked, locked_fields })
}

/// Values of each key, in row order.
fn group<T>(rows: impl IntoIterator<Item = (Uuid, T)>) -> HashMap<Uuid, Vec<T>> {
    let mut map: HashMap<Uuid, Vec<T>> = HashMap::new();
    for (id, value) in rows {
        map.entry(id).or_default().push(value);
    }
    map
}

fn image(r: &ImageRow) -> Option<Image> {
    let (disk, path) = location(&r.Path)?;
    let mut image = Image {
        kind: IMAGE_TYPES.get(r.ImageType as usize)?.to_string(),
        disk: disk.to_owned(),
        path,
        blurhash: r.Blurhash.as_deref().map(|b| String::from_utf8_lossy(b).into_owned()),
        width: Some(r.Width),
        height: Some(r.Height),
        modified: r.DateModified.as_deref().and_then(instant).map(|t| t.as_second()),
        tag: None,
        extracted: false,
    };
    image.stamp();
    Some(image)
}

/// Disk and path of a Jellyfin image file, or `None` when we don't keep it.
fn location(path: &str) -> Option<(&'static str, String)> {
    if let Some(rest) = path.strip_prefix("/config/") {
        Some(("jellyfin", rest.to_owned()))
    } else if let Some(rest) = path.strip_prefix("%MetadataPath%/") {
        Some(("jellyfin", format!("metadata/{rest}")))
    } else if let Some(rest) = path.strip_prefix("%AppDataPath%/") {
        Some(("jellyfin", format!("data/{rest}")))
    } else {
        Some(("media", media_rel(path)?.to_owned()))
    }
}

/// A stream's columns as ours: the type written as its name, the path relative to the media root.
fn stream(s: StreamRow) -> MediaStream {
    MediaStream {
        index: Some(s.StreamIndex),
        kind: STREAM_TYPES.get(s.StreamType as usize).map(|t| t.to_string()).unwrap_or_default(),
        codec: s.Codec,
        language: s.Language,
        title: s.Title,
        is_default: s.IsDefault,
        is_forced: s.IsForced,
        is_external: s.IsExternal,
        is_hearing_impaired: s.IsHearingImpaired,
        channels: s.Channels.map(i64::from),
        channel_layout: s.ChannelLayout,
        bit_rate: s.BitRate,
        bit_depth: s.BitDepth.map(i64::from),
        sample_rate: s.SampleRate.map(i64::from),
        width: s.Width.map(i64::from),
        height: s.Height.map(i64::from),
        average_frame_rate: s.AverageFrameRate,
        real_frame_rate: s.RealFrameRate,
        profile: s.Profile,
        level: s.Level,
        pixel_format: s.PixelFormat,
        color_primaries: s.ColorPrimaries,
        color_space: s.ColorSpace,
        color_transfer: s.ColorTransfer,
        aspect_ratio: s.AspectRatio,
        is_interlaced: s.IsInterlaced,
        path: s.Path.as_deref().and_then(media_rel).map(str::to_owned),
        ref_frames: s.RefFrames.map(i64::from),
        time_base: s.TimeBase,
        ..Default::default()
    }
}
