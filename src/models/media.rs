//! The `media` column of an item: what ffprobe found in its file(s), as stored and as read back.

use std::fmt;
use std::ops::{Deref, DerefMut};
use std::sync::OnceLock;

use laravel::db;
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use crate::jobs::trickplay::{INTERVAL_MS, TILES};

/// The container, streams and chapters of a file, its stacked parts and its seek thumbnails.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, db::Json, schemars::JsonSchema)]
#[serde(default)]
pub struct Media {
    pub container: Option<String>,
    /// ffprobe's format name as Jellyfin's `Container` sends it ("mkv,webm", "mov,mp4,m4a,3gp,3g2,mj2"); None before it was kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    /// The container's bitrate in bit/s, as Jellyfin's probe reads it; None for files probed before it was kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bitrate: Option<i64>,
    /// The probed duration in 100 ns ticks, as Jellyfin's `RunTimeTicks`; None for stacks and files probed before it was kept.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ticks: Option<i64>,
    pub streams: Vec<MediaStream>,
    pub chapters: Vec<Chapter>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub additional_parts: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trickplay: Option<Trickplay>,
    /// The widths made after `trickplay`, which holds the first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub other_trickplays: Vec<Trickplay>,
}

impl Media {
    /// Every width made, the first one first.
    pub fn trickplays(&self) -> impl Iterator<Item = &Trickplay> {
        self.trickplay.iter().chain(&self.other_trickplays)
    }
}

/// One track of a file, keys in snake_case; `kind` is "Video", "Audio", "Subtitle", "EmbeddedImage" or "Data".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct MediaStream {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<i64>,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codec: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    pub is_default: bool,
    pub is_forced: bool,
    /// ffprobe's `original` disposition: the track in the language the film was made in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub is_original: bool,
    pub is_external: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_hearing_impaired: Option<bool>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub uploaded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channels: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_layout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bit_rate: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bit_depth: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub average_frame_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub real_frame_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pixel_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_primaries: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_space: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_transfer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ref_frames: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_base: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_interlaced: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codec_tag: Option<String>,
    /// ffprobe's "DOVI configuration record" side data, then the HDR10+ metadata of the first video frame.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dv_version_major: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dv_version_minor: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dv_profile: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dv_level: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rpu_present_flag: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub el_present_flag: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bl_present_flag: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dv_bl_signal_compatibility_id: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hdr10_plus_present_flag: Option<bool>,
    /// Where an external or uploaded track lives, relative to its disk.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// A chapter mark; `start_seconds` is the position in the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Chapter {
    pub start_seconds: f64,
    pub name: Option<String>,
    /// When `ExtractChapterImages` made the chapter's image, in Unix seconds; absent when it has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_date: Option<i64>,
}

/// Seek thumbnails made by `GenerateTrickplay`: their width and height in pixels, their count, and the tile grid and interval.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(default)]
pub struct Trickplay {
    pub width: i64,
    pub height: i64,
    pub count: i64,
    pub tiles: i64,
    pub bandwidth: i64,
    /// None in rows made before the grid was kept, which were the default grid.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tile_width: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tile_height: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interval_ms: Option<i64>,
}

impl Trickplay {
    /// Tile columns, tile rows and interval in ms, with the defaults for rows that do not keep them.
    pub fn grid(&self) -> (i64, i64, i64) {
        (self.tile_width.unwrap_or(TILES), self.tile_height.unwrap_or(TILES), self.interval_ms.unwrap_or(INTERVAL_MS))
    }
}

/// A `media` column as read: kept as its JSON until a field is used, so a list of items decodes only what it shows.
#[derive(Clone, Default, db::Json)]
pub struct Stored {
    raw: Option<Box<RawValue>>,
    media: OnceLock<Media>,
}

impl From<Media> for Stored {
    fn from(media: Media) -> Self {
        Self { raw: None, media: OnceLock::from(media) }
    }
}

impl Deref for Stored {
    type Target = Media;

    fn deref(&self) -> &Media {
        self.media.get_or_init(|| self.raw.as_ref().and_then(|raw| serde_json::from_str(raw.get()).ok()).unwrap_or_default())
    }
}

impl DerefMut for Stored {
    fn deref_mut(&mut self) -> &mut Media {
        let _ = &**self;
        self.raw = None;
        self.media.get_mut().expect("decoded just above")
    }
}

impl Serialize for Stored {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match (self.media.get(), &self.raw) {
            (None, Some(raw)) => raw.serialize(serializer),
            _ => (**self).serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for Stored {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self { raw: Some(Box::<RawValue>::deserialize(deserializer)?), media: OnceLock::new() })
    }
}

impl PartialEq for Stored {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl fmt::Debug for Stored {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        (**self).fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Media, Stored};

    #[test]
    fn stored_media_reads_back_unchanged() {
        let stored = json!({
            "container": "mkv",
            "streams": [
                { "index": 0, "type": "Video", "codec": "hevc", "is_default": true, "is_forced": false, "is_external": false,
                  "is_hearing_impaired": false, "is_interlaced": false, "width": 1920, "height": 1080, "average_frame_rate": 23.976,
                  "real_frame_rate": 23.976, "level": 150.0, "profile": "Main 10", "pixel_format": "yuv420p10le", "bit_depth": 10,
                  "color_primaries": "bt2020", "color_space": "bt2020nc", "color_transfer": "smpte2084", "aspect_ratio": "16:9",
                  "ref_frames": 4, "time_base": "1/24000" },
                { "index": 1, "type": "Audio", "codec": "eac3", "language": "fre", "title": "VF", "is_default": true, "is_forced": false,
                  "is_external": false, "is_hearing_impaired": false, "is_interlaced": false, "channels": 6, "channel_layout": "5.1(side)",
                  "bit_rate": 640000, "sample_rate": 48000 },
                { "index": 2, "type": "Subtitle", "codec": "PGSSUB", "language": "eng", "is_default": false, "is_forced": true,
                  "is_external": false, "is_hearing_impaired": false, "is_interlaced": false },
                { "index": 3, "type": "Subtitle", "codec": "srt", "language": "fre", "is_default": false, "is_forced": false,
                  "is_external": true, "uploaded": true, "is_hearing_impaired": false, "path": "subtitles/uploaded/x-3.srt" },
                { "index": 4, "type": "EmbeddedImage", "codec": "ttf", "file_name": "arial.ttf", "mime_type": "application/x-truetype-font",
                  "is_default": false, "is_forced": false, "is_external": false, "is_hearing_impaired": false, "is_interlaced": false }
            ],
            "chapters": [{ "start_seconds": 0.0, "name": "Intro" }, { "start_seconds": 90.5, "name": null }],
            "additional_parts": ["film cd2.mkv"],
            "trickplay": { "width": 320, "height": 180, "count": 25, "tiles": 1, "bandwidth": 800 }
        });
        let media: Media = serde_json::from_value(stored.clone()).expect("a stored row reads back");
        assert_eq!(media.streams[1].channels, Some(6));
        assert_eq!(media.streams[3].path.as_deref(), Some("subtitles/uploaded/x-3.srt"));
        assert_eq!(serde_json::to_value(&media).unwrap(), stored);
        // Read lazily: the list columns come from it, and an untouched column writes back as it was read.
        let mut lazy: Stored = serde_json::from_value(stored.clone()).expect("a stored row reads back lazily");
        assert_eq!(crate::models::Item::media_columns(Some(&lazy)), (Some(String::from("mkv")), true, Some(2), None));
        assert_eq!(serde_json::to_value(&lazy).unwrap(), stored);
        assert_eq!(*lazy, media);
        lazy.container = Some(String::from("mp4"));
        assert_eq!(serde_json::to_value(&lazy).unwrap()["container"], "mp4");
    }
}

/// The file's own track number of an API index: Jellyfin numbers the external files' tracks first.
pub fn file_index(streams: &[MediaStream], index: i64) -> i64 {
    index - streams.iter().filter(|s| s.is_external && s.index.is_some_and(|i| i < index)).count() as i64
}

#[cfg(test)]
mod file_index_tests {
    use super::*;

    #[test]
    fn external_tracks_numbered_first_are_skipped() {
        let track = |index, is_external| MediaStream { index: Some(index), is_external, ..Default::default() };
        let streams = [track(0, true), track(1, true), track(2, false), track(3, false)];
        assert_eq!((file_index(&streams, 2), file_index(&streams, 3)), (0, 1));
        assert_eq!(file_index(&[track(0, false), track(1, false)], 1), 1);
    }
}

pub const TEXT_SUBTITLE_CODECS: [&str; 7] = ["subrip", "srt", "ass", "ssa", "webvtt", "vtt", "mov_text"];

/// Jellyfin's `MediaStream.GetVideoColorRange`: (VideoRange, VideoRangeType) from the transfer and the Dolby Vision record.
pub fn video_color_range(s: &MediaStream) -> (&'static str, &'static str) {
    if s.kind != "Video" {
        return ("Unknown", "Unknown");
    }
    let is = |value: &Option<String>, expected: &str| value.as_deref().is_some_and(|v| v.eq_ignore_ascii_case(expected));
    let (pq, hlg) = (is(&s.color_transfer, "smpte2084"), is(&s.color_transfer, "arib-std-b67"));
    let base = if pq || hlg { "HDR" } else { "SDR" };
    let hdr10_plus = s.hdr10_plus_present_flag == Some(true);
    let compat = s.dv_bl_signal_compatibility_id;
    let flagged = s.rpu_present_flag == Some(1) && s.bl_present_flag == Some(1) && matches!(compat, Some(0 | 1 | 2 | 4 | 6));
    let tagged = ["dovi", "dvh1", "dvhe", "dav1"].iter().any(|t| is(&s.codec_tag, t));
    if !(flagged && matches!(s.dv_profile, Some(5 | 7 | 8 | 10)) || tagged) {
        return match (pq, hlg) {
            (true, _) => ("HDR", if hdr10_plus { "HDR10Plus" } else { "HDR10" }),
            (_, true) => ("HDR", "HLG"),
            _ => ("SDR", "SDR"),
        };
    }
    let range = match (s.dv_profile, compat) {
        (Some(5), _) | (Some(10), Some(0)) => ("HDR", "DOVI"),
        (Some(8 | 10), Some(1)) => ("HDR", "DOVIWithHDR10"),
        (Some(8 | 10), Some(4)) => ("HDR", "DOVIWithHLG"),
        (Some(8 | 10), Some(2)) => ("SDR", "DOVIWithSDR"),
        (Some(8 | 10), _) => (base, "DOVIInvalid"),
        (Some(7), _) => ("HDR", "DOVIWithEL"),
        _ => ("SDR", "SDR"),
    };
    let transfer = match range.1 {
        "DOVIWithHDR10" | "DOVIWithEL" => Some("smpte2084"),
        "DOVIWithHLG" => Some("arib-std-b67"),
        _ => None,
    };
    if transfer.is_some_and(|t| !is(&s.color_space, "bt2020nc") || !is(&s.color_transfer, t) || !is(&s.color_primaries, "bt2020")) {
        return (base, "DOVIInvalid");
    }
    match range.1 {
        "DOVIWithHDR10" if hdr10_plus => ("HDR", "DOVIWithHDR10Plus"),
        "DOVIWithEL" if hdr10_plus => ("HDR", "DOVIWithELHDR10Plus"),
        _ => range,
    }
}
