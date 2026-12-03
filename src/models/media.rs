//! The `media` column of an item: what ffprobe found in its file(s), as stored and as read back.

use laravel::db;
use serde::{Deserialize, Serialize};

/// The container, streams and chapters of a file, its stacked parts and its seek thumbnails.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, db::Json)]
#[serde(default)]
pub struct Media {
    pub container: Option<String>,
    pub streams: Vec<MediaStream>,
    pub chapters: Vec<Chapter>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub additional_parts: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trickplay: Option<Trickplay>,
}

/// One track of a file, keys in snake_case; `kind` is "Video", "Audio", "Subtitle", "EmbeddedImage" or "Data".
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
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
    /// Where an external or uploaded track lives, relative to its disk.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// A chapter mark; `start_seconds` is the position in the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Chapter {
    pub start_seconds: f64,
    pub name: Option<String>,
}

/// Seek thumbnails made by `GenerateTrickplay`: their width and height in pixels, and their count.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Trickplay {
    pub width: i64,
    pub height: i64,
    pub count: i64,
    pub tiles: i64,
    pub bandwidth: i64,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::Media;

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
    }
}
