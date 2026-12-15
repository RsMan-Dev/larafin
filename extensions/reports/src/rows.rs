//! One report line per item: the columns of the table and the CSV, and the test of the fields an item lacks.

use std::collections::BTreeMap;

use larafin_sdk::serde_json::Value;
use serde::{Deserialize, Serialize};

pub const HEADER: [&str; 13] = ["Name", "Year", "Type", "Library", "Path", "Container", "VideoCodec", "Resolution", "AudioCodec", "Size", "RunTime", "DateAdded", "ProviderIds"];

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Row {
    pub name: String,
    pub year: Option<i64>,
    #[serde(rename = "Type")]
    pub kind: String,
    pub library: String,
    pub path: String,
    pub container: String,
    pub video_codec: String,
    pub resolution: String,
    pub audio_codec: String,
    pub size: Option<i64>,
    pub run_time: Option<i64>,
    pub date_added: String,
    pub provider_ids: BTreeMap<String, String>,
}

pub fn cells(row: &Row) -> Vec<String> {
    let number = |n: Option<i64>| n.map(|n| n.to_string()).unwrap_or_default();
    vec![
        row.name.clone(),
        number(row.year),
        row.kind.clone(),
        row.library.clone(),
        row.path.clone(),
        row.container.clone(),
        row.video_codec.clone(),
        row.resolution.clone(),
        row.audio_codec.clone(),
        number(row.size),
        number(row.run_time),
        row.date_added.clone(),
        row.provider_ids.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(";"),
    ]
}

/// The first media source's streams, where the codecs, the resolution and the subtitles are.
fn streams(item: &Value) -> &[Value] {
    item["MediaSources"][0]["MediaStreams"].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}

/// The label of a picture size: 4K, 1080p, 720p, 480p, else SD, empty when unknown.
pub fn resolution(width: Option<i64>, height: Option<i64>) -> String {
    let (w, h) = (width.unwrap_or(0), height.unwrap_or(0));
    match () {
        _ if w >= 3840 || h >= 2160 => "4K",
        _ if w >= 1920 || h >= 1080 => "1080p",
        _ if w >= 1280 || h >= 720 => "720p",
        _ if w >= 720 || h >= 480 => "480p",
        _ if w > 0 || h > 0 => "SD",
        _ => "",
    }
    .to_owned()
}

/// The row of an item from Jellyfin's `Items` (with `Fields=Path,MediaSources,ProviderIds,Overview,DateCreated`).
pub fn row(item: &Value, library: &str) -> Row {
    let streams = streams(item);
    let codec = |kind: &str| streams.iter().find(|s| s["Type"] == kind).map(|s| text(s, "Codec")).unwrap_or_default();
    let video = streams.iter().find(|s| s["Type"] == "Video");
    let series = text(item, "SeriesName");
    let name = text(item, "Name");
    Row {
        name: if series.is_empty() { name } else { format!("{series} · {name}") },
        year: item["ProductionYear"].as_i64(),
        kind: text(item, "Type"),
        library: library.to_owned(),
        path: text(item, "Path"),
        container: item["MediaSources"][0]["Container"].as_str().unwrap_or_default().to_owned(),
        video_codec: codec("Video"),
        resolution: video.map(|v| resolution(v["Width"].as_i64(), v["Height"].as_i64())).unwrap_or_default(),
        audio_codec: codec("Audio"),
        size: item["MediaSources"][0]["Size"].as_i64(),
        run_time: item["RunTimeTicks"].as_i64().map(|ticks| ticks / 600_000_000),
        date_added: text(item, "DateCreated"),
        provider_ids: item["ProviderIds"].as_object().map(|ids| ids.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned()))).collect()).unwrap_or_default(),
    }
}

/// Whether the item lacks `field`: `Overview`, `Image` (a primary image), `ProviderIds` or `Subtitles`.
pub fn lacks(item: &Value, field: &str) -> bool {
    match field {
        "Overview" => text(item, "Overview").is_empty(),
        "Image" => item["ImageTags"]["Primary"].as_str().is_none_or(str::is_empty),
        "ProviderIds" => item["ProviderIds"].as_object().is_none_or(|ids| ids.is_empty()),
        "Subtitles" => item["MediaSources"].as_array().is_some_and(|s| !s.is_empty()) && !streams(item).iter().any(|s| s["Type"] == "Subtitle"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use larafin_sdk::serde_json::json;

    use super::{lacks, resolution, row};

    #[test]
    fn labels_the_resolution() {
        assert_eq!(resolution(Some(3840), Some(2160)), "4K");
        assert_eq!(resolution(Some(1920), Some(800)), "1080p");
        assert_eq!(resolution(Some(1280), Some(534)), "720p");
        assert_eq!(resolution(Some(720), Some(480)), "480p");
        assert_eq!(resolution(Some(640), Some(360)), "SD");
        assert_eq!(resolution(None, None), "");
    }

    #[test]
    fn reads_a_row_from_an_item() {
        let item = json!({
            "Name": "Heat", "Type": "Movie", "ProductionYear": 1995, "Path": "/m/Heat.mkv", "DateCreated": "2026-01-02T03:04:05.0000000Z",
            "RunTimeTicks": 26_400_000_000i64, "ProviderIds": {"Tmdb": "949", "Imdb": "tt0113277"}, "Overview": "A crew.",
            "ImageTags": {"Primary": "abc"},
            "MediaSources": [{"Container": "mkv", "Size": 1500, "MediaStreams": [
                {"Type": "Video", "Codec": "hevc", "Width": 1920, "Height": 1080},
                {"Type": "Audio", "Codec": "eac3"},
                {"Type": "Subtitle", "Codec": "srt"}
            ]}]
        });
        let r = row(&item, "Films");
        assert_eq!((r.name.as_str(), r.year, r.kind.as_str(), r.library.as_str()), ("Heat", Some(1995), "Movie", "Films"));
        assert_eq!((r.container.as_str(), r.video_codec.as_str(), r.resolution.as_str(), r.audio_codec.as_str()), ("mkv", "hevc", "1080p", "eac3"));
        assert_eq!((r.size, r.run_time), (Some(1500), Some(44)));
        assert_eq!(r.provider_ids.get("Imdb").map(String::as_str), Some("tt0113277"));
    }

    #[test]
    fn episodes_carry_their_series() {
        let item = json!({"Name": "Pilot", "Type": "Episode", "SeriesName": "Lost"});
        assert_eq!(row(&item, "TV").name, "Lost · Pilot");
    }

    #[test]
    fn finds_the_missing_fields() {
        let bare = json!({"Name": "x", "MediaSources": [{"MediaStreams": [{"Type": "Video"}]}]});
        for field in ["Overview", "Image", "ProviderIds", "Subtitles"] {
            assert!(lacks(&bare, field), "{field}");
        }
        let series = json!({"Name": "Lost", "Type": "Series"});
        assert!(lacks(&series, "Image") && !lacks(&series, "Subtitles"));
        let full = json!({"Overview": "o", "ImageTags": {"Primary": "t"}, "ProviderIds": {"Tmdb": "1"}, "MediaSources": [{"MediaStreams": [{"Type": "Subtitle"}]}]});
        for field in ["Overview", "Image", "ProviderIds", "Subtitles"] {
            assert!(!lacks(&full, field), "{field}");
        }
    }
}
