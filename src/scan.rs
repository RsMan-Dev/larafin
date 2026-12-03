//! Scans the library folders of the `media` disk: new files become items, vanished files are removed.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::Path;
use std::str::FromStr;

use laravel::console::{Console, command};
use laravel::model::create;
use laravel::prelude::*;
use laravel::process::Process;
use laravel::storage;
use laravel::str::Uuid;
use laravel::stream::TryStreamExt;
use serde_json::{Value, json};

use crate::config::transcoding::Transcoding;
use crate::models::{Item, Library, media_file};

pub const VIDEO_EXTENSIONS: [&str; 13] = ["mkv", "mp4", "m4v", "avi", "mov", "webm", "ts", "m2ts", "wmv", "flv", "mpg", "mpeg", "ogv"];
const EXTRA_FOLDERS: [&str; 10] = ["extras", "featurettes", "behind the scenes", "deleted scenes", "interviews", "scenes", "shorts", "trailers", "clips", "samples"];
const EXTRA_SUFFIXES: [&str; 9] = ["-trailer", "-featurette", "-behindthescenes", "-deleted", "-interview", "-scene", "-short", "-clip", "sample"];

#[derive(Debug, Default)]
pub struct Counts {
    pub added: u64,
    pub removed: u64,
}

/// Adds the video files of a library that have no item yet, then removes the items whose file is gone.
pub async fn scan(library: &Library, ffprobe: &str) -> laravel::Result<Counts> {
    let mut counts = Counts::default();
    if !matches!(library.kind.as_str(), "movies" | "tvshows") {
        return Ok(counts);
    }
    let disk = storage::disk("media")?;
    let mut found: Vec<(&str, String)> = Vec::new();
    for root in library.paths.as_array().into_iter().flatten().filter_map(Value::as_str) {
        let root = root.trim_matches('/');
        let files: Vec<String> = disk.all_files(root).try_collect().await?;
        // Every file counts as present; only videos that are not extras become items.
        found.extend(files.into_iter().map(|f| (root, f)));
    }

    let mut items = Item::query().filter(Item::library_id.eq(library.id)).get().await?;
    for (root, file) in found.iter().filter(|(_, f)| is_video(f) && !is_extra(f)) {
        let (root, file) = (*root, file.as_str());
        if items.iter().any(|i| i.path.as_deref() == Some(file)) {
            continue;
        }
        let rel = file.strip_prefix(root).unwrap_or(file).trim_start_matches('/');
        let parts: Vec<&str> = rel.split('/').collect();
        let last = parts[parts.len() - 1];
        let (stem, ext) = last.rsplit_once('.').unwrap_or((last, ""));
        if library.kind == "tvshows" && parts.len() < 2 {
            continue;
        }
        let size = disk.size(file).await? as i64;
        let info = probe(ffprobe, &media_file(file)?).await.unwrap_or(Value::Null);
        let (media, runtime) = media_from_probe(&info, &ext.to_lowercase());

        if library.kind == "movies" {
            let source = if parts.len() > 1 { parts[parts.len() - 2] } else { stem };
            let (name, year) = title_and_year(source);
            create!(Item { library_id: library.id, kind: "Movie", name: name.clone(), sort_name: name, year: year, path: file.to_owned(), size: size, media: media, runtime_seconds: runtime }).await?;
        } else {
            let series_path = format!("{root}/{}", parts[0]);
            let series = match items.iter().find(|i| i.kind == "Series" && i.path.as_deref() == Some(series_path.as_str())).map(|i| i.id) {
                Some(id) => id,
                None => {
                    let (name, year) = title_and_year(parts[0]);
                    let series = create!(Item { library_id: library.id, kind: "Series", name: name.clone(), sort_name: name, year: year, path: series_path }).await?;
                    let id = series.id;
                    items.push(series);
                    id
                }
            };
            let parsed = episode(stem);
            let folder = (parts.len() > 2).then(|| parts[parts.len() - 2]).and_then(season_number);
            let number = parsed.map(|(season, _, _)| season).or(folder).unwrap_or(1);
            let season = match items.iter().find(|i| i.kind == "Season" && i.parent_id == Some(series) && i.index_number == Some(number)).map(|i| i.id) {
                Some(id) => id,
                None => {
                    let name = if number == 0 { "Specials".to_owned() } else { format!("Season {number}") };
                    let season = create!(Item { library_id: library.id, kind: "Season", parent_id: series, series_id: series, name: name.clone(), sort_name: name, index_number: number }).await?;
                    let id = season.id;
                    items.push(season);
                    id
                }
            };
            let name = match parsed {
                Some((_, e, rest)) => match rest.trim_matches([' ', '-', '.']) {
                    "" => format!("Episode {e}"),
                    text => text.to_owned(),
                },
                None => stem.to_owned(),
            };
            let index = parsed.map(|(_, e, _)| e);
            create!(Item { library_id: library.id, kind: "Episode", parent_id: season, series_id: series, parent_index_number: number, index_number: index, name: name.clone(), sort_name: name, path: file.to_owned(), size: size, media: media, runtime_seconds: runtime }).await?;
        }
        counts.added += 1;
    }

    // An unmounted share lists nothing: only roots that listed a file may lose items.
    let live: HashSet<&str> = found.iter().map(|(root, _)| *root).collect();
    let listed: HashSet<&str> = found.iter().map(|(_, f)| f.as_str()).collect();
    let under_live = |p: &str| live.iter().any(|root| p.starts_with(&format!("{root}/")));
    let gone: Vec<Uuid> = items
        .iter()
        .filter(|i| matches!(i.kind.as_str(), "Movie" | "Episode") && i.path.as_deref().is_some_and(|p| under_live(p) && !listed.contains(p)))
        .map(|i| i.id)
        .collect();
    if !gone.is_empty() {
        counts.removed = Item::query().filter(Item::id.is_in(&gone)).delete().await?;
        prune(library, "Season").await?;
        prune(library, "Series").await?;
    }
    Ok(counts)
}

/// Deletes the items of `kind` in the library that have no child left.
async fn prune(library: &Library, kind: &str) -> laravel::Result<u64> {
    let items = Item::query().filter(Item::library_id.eq(library.id)).get().await?;
    let parents: HashSet<Uuid> = items.iter().filter_map(|i| i.parent_id).collect();
    let empty: Vec<Uuid> = items.iter().filter(|i| i.kind == kind && !parents.contains(&i.id)).map(|i| i.id).collect();
    if empty.is_empty() {
        return Ok(0);
    }
    Item::query().filter(Item::id.is_in(&empty)).delete().await
}

#[command("library:scan")]
async fn scan_libraries(console: &mut Console) -> laravel::Result<u8> {
    let ffprobe = laravel::config().section::<Transcoding>().ffprobe.clone();
    for library in Library::query().order_by(Library::name).get().await? {
        let counts = scan(&library, &ffprobe).await?;
        console.line(format!("{}: {counts:?}", library.name));
    }
    Ok(0)
}

/// The ffprobe JSON of a file: format, streams and chapters.
pub async fn probe(ffprobe: &str, file: &Path) -> laravel::Result<Value> {
    let flags = ["-v", "error", "-print_format", "json", "-show_format", "-show_streams", "-show_chapters"];
    let args: Vec<&OsStr> = std::iter::once(ffprobe).chain(flags).map(OsStr::new).chain([file.as_os_str()]).collect();
    let result = Process::new(args).timeout(2.minutes()).run().await?.ensure_successful()?;
    Ok(serde_json::from_slice(result.output_bytes())?)
}

/// The `media` JSON of a file (container, streams, chapters) and its runtime in seconds.
pub fn media_from_probe(probe: &Value, container: &str) -> (Value, Option<i32>) {
    let streams: Vec<Value> = probe["streams"].as_array().into_iter().flatten().map(stream).collect();
    let chapters: Vec<Value> = probe["chapters"].as_array().into_iter().flatten().map(|c| json!({ "start_seconds": text::<f64>(&c["start_time"]).unwrap_or_default(), "name": c["tags"]["title"] })).collect();
    let runtime = text::<f64>(&probe["format"]["duration"]).map(|d| d.round() as i32);
    (json!({ "container": container, "streams": streams, "chapters": chapters }), runtime)
}

fn stream(s: &Value) -> Value {
    let kind = match s["codec_type"].as_str() {
        Some("video") => "Video",
        Some("audio") => "Audio",
        Some("subtitle") => "Subtitle",
        Some("attachment") => "EmbeddedImage",
        _ => "Data",
    };
    let flag = |name: &str| s["disposition"][name] == 1;
    let mut row = json!({
        "index": s["index"],
        "type": kind,
        "codec": match s["codec_name"].as_str() {
            Some("hdmv_pgs_subtitle") => json!("PGSSUB"),
            Some("dvd_subtitle") => json!("DVDSUB"),
            _ => s["codec_name"].clone(),
        },
        "language": s["tags"]["language"],
        "title": s["tags"]["title"],
        "file_name": s["tags"]["filename"],
        "mime_type": s["tags"]["mimetype"],
        "is_default": flag("default"),
        "is_forced": flag("forced"),
        "is_external": false,
        "is_hearing_impaired": flag("hearing_impaired"),
        "channels": s["channels"],
        "channel_layout": s["channel_layout"],
        "bit_rate": text::<i64>(&s["bit_rate"]).or_else(|| text(&s["tags"]["BPS"])).or_else(|| text(&s["tags"]["BPS-eng"])),
        "bit_depth": bit_depth(s, kind),
        "sample_rate": text::<i32>(&s["sample_rate"]),
        "width": s["width"],
        "height": s["height"],
        "average_frame_rate": rate(&s["avg_frame_rate"]),
        "real_frame_rate": rate(&s["r_frame_rate"]),
        "profile": s["profile"],
        "level": s["level"].as_f64(),
        "pixel_format": s["pix_fmt"],
        "color_primaries": s["color_primaries"],
        "color_space": s["color_space"],
        "color_transfer": s["color_transfer"],
        "aspect_ratio": aspect_ratio(s),
        "ref_frames": s["refs"],
        "time_base": s["time_base"],
        "is_interlaced": s["field_order"].as_str().is_some_and(|f| f != "progressive"),
    });
    row.as_object_mut().unwrap().retain(|_, v| !v.is_null());
    row
}

/// Bits per sample, else from the pixel format (yuv420p10le is 10 bits), as players expect it for video.
fn bit_depth(s: &Value, kind: &str) -> Option<i32> {
    let samples = text::<i32>(&s["bits_per_raw_sample"]).or_else(|| s["bits_per_sample"].as_i64().map(|b| b as i32)).filter(|b| *b > 0);
    let pixels = s["pix_fmt"].as_str().filter(|_| kind == "Video").map(|f| if f.contains("12") { 12 } else if f.contains("10") { 10 } else { 8 });
    samples.or(pixels)
}

/// The display ratio named as players show it ("16:9", "2.40:1"), else as ffprobe gives it.
fn aspect_ratio(s: &Value) -> Option<String> {
    let given = s["display_aspect_ratio"].as_str().filter(|r| !r.starts_with("0:"));
    let (w, h) = given.and_then(|r| r.split_once(':')).and_then(|(w, h)| Some((w.parse::<f64>().ok()?, h.parse::<f64>().ok()?)))
        .or_else(|| Some((s["width"].as_f64()?, s["height"].as_f64()?)))?;
    let ratio = w / h;
    let named = [(1.7778, 0.03, "16:9"), (1.3333, 0.05, "4:3"), (1.41, 0.01, "1.41:1"), (1.5, 0.01, "1.5:1"), (1.6, 0.01, "1.6:1"), (1.6667, 0.01, "5:3"), (1.85, 0.02, "1.85:1"), (2.35, 0.025, "2.35:1"), (2.4, 0.025, "2.40:1")];
    named.iter().find(|(r, delta, _)| (ratio - r).abs() <= *delta).map(|(_, _, name)| name.to_string()).or_else(|| given.map(str::to_owned))
}

/// A number written as text, as ffprobe writes most values.
fn text<T: FromStr>(v: &Value) -> Option<T> {
    v.as_str()?.parse().ok()
}

/// A frame rate written "num/den", None when the denominator is 0.
fn rate(v: &Value) -> Option<f64> {
    let (num, den) = v.as_str()?.split_once('/')?;
    let (num, den): (f64, f64) = (num.parse().ok()?, den.parse().ok()?);
    (den != 0.0).then(|| num / den)
}

/// Title and year of a movie or show name: "Alien (1979)" and "Alien.1979.1080p" both give ("Alien", Some(1979)).
pub fn title_and_year(name: &str) -> (String, Option<i32>) {
    let name = name.split('[').next().unwrap_or(name);
    let name = if name.contains(' ') { name.to_owned() } else { name.replace(['.', '_'], " ") };
    let words: Vec<&str> = name.split_whitespace().collect();
    let year = words.iter().enumerate().skip(1).rev().find_map(|(i, w)| {
        let digits = w.trim_matches(['(', ')']);
        let year: i32 = digits.parse().ok().filter(|y| digits.len() == 4 && (1900..=2099).contains(y))?;
        Some((i, year))
    });
    let (title, year) = match year {
        Some((i, year)) => (&words[..i], Some(year)),
        None => (&words[..], None),
    };
    (title.join(" ").trim_matches(['(', '-']).to_owned(), year)
}

/// Season and episode numbers of a file stem: "Show - S01E02 - Pilot" gives (1, 2), "Show 2x05" gives (2, 5).
pub fn episode_numbers(stem: &str) -> Option<(i32, i32)> {
    episode(stem).map(|(season, episode, _)| (season, episode))
}

/// Season, episode and the text after them, as `episode_numbers` finds them.
fn episode(stem: &str) -> Option<(i32, i32, &str)> {
    stem.char_indices().find_map(|(i, c)| {
        let (season, rest) = match c {
            's' | 'S' => digits(&stem[i + 1..])?,
            c if c.is_ascii_digit() && !stem[..i].ends_with(|p: char| p.is_ascii_digit()) => digits(&stem[i..])?,
            _ => return None,
        };
        let (episode, rest) = digits(rest.strip_prefix(['e', 'E', 'x', 'X'])?)?;
        Some((season, episode, rest))
    })
}

/// A leading run of digits, and the text after it.
fn digits(s: &str) -> Option<(i32, &str)> {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    Some((s[..end].parse().ok()?, &s[end..]))
}

/// The season number of a folder: "Season 1", "Saison 02", "S03" and "Specials" (0).
pub fn season_number(folder: &str) -> Option<i32> {
    let folder = folder.to_lowercase();
    if folder == "specials" {
        return Some(0);
    }
    let number = folder.strip_prefix("season").or(folder.strip_prefix("saison")).or(folder.strip_prefix('s'))?;
    number.trim().parse().ok()
}

fn is_video(file: &str) -> bool {
    file.rsplit_once('.').is_some_and(|(_, ext)| VIDEO_EXTENSIONS.iter().any(|e| e.eq_ignore_ascii_case(ext)))
}

/// Trailers, samples and bonus clips, by their folder or file name suffix.
fn is_extra(file: &str) -> bool {
    let lower = file.to_lowercase();
    let mut parts = lower.rsplit('/');
    let stem = parts.next().unwrap_or_default().rsplit_once('.').map_or(lower.as_str(), |(stem, _)| stem);
    EXTRA_SUFFIXES.iter().any(|s| stem.ends_with(s)) || parts.any(|folder| EXTRA_FOLDERS.contains(&folder))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extras_are_not_items() {
        assert!(is_extra("tv/Show/Season 1/Show S01E01-sample.mkv"));
        assert!(is_extra("movies/Alien (1979)/Trailers/teaser.mp4"));
        assert!(!is_extra("tv/Show/Season 1/Show S01E01.mkv"));
    }

    #[test]
    fn titles_and_years() {
        assert_eq!(title_and_year("Alien (1979)"), ("Alien".to_owned(), Some(1979)));
        assert_eq!(title_and_year("Alien.1979.1080p.BluRay"), ("Alien".to_owned(), Some(1979)));
        assert_eq!(title_and_year("The Thing (1982) [1080p]"), ("The Thing".to_owned(), Some(1982)));
        assert_eq!(title_and_year("Heat"), ("Heat".to_owned(), None));
        assert_eq!(title_and_year("1917 (2019)"), ("1917".to_owned(), Some(2019)));
    }

    #[test]
    fn episodes_and_seasons() {
        assert_eq!(episode_numbers("Show - S01E02 - Pilot"), Some((1, 2)));
        assert_eq!(episode_numbers("show.s1e10"), Some((1, 10)));
        assert_eq!(episode_numbers("Show 2x05"), Some((2, 5)));
        assert_eq!(episode_numbers("Pilot"), None);
        assert_eq!(season_number("Season 1"), Some(1));
        assert_eq!(season_number("Saison 02"), Some(2));
        assert_eq!(season_number("S03"), Some(3));
        assert_eq!(season_number("Specials"), Some(0));
        assert_eq!(season_number("Extras"), None);
    }

    #[test]
    fn probe_becomes_media() {
        let probe = json!({
            "streams": [
                { "index": 0, "codec_type": "video", "codec_name": "hevc", "width": 1920, "height": 1080, "avg_frame_rate": "24000/1001", "disposition": { "default": 1 } },
                { "index": 1, "codec_type": "audio", "codec_name": "eac3", "channels": 6, "tags": { "language": "fre" }, "disposition": { "default": 1 } }
            ],
            "chapters": [{ "start_time": "0.000000", "tags": { "title": "Intro" } }],
            "format": { "duration": "7020.4" }
        });
        let (media, runtime) = media_from_probe(&probe, "mkv");
        assert_eq!(runtime, Some(7020));
        assert_eq!(media["streams"][0]["type"], "Video");
        assert_eq!(media["streams"][0]["codec"], "hevc");
        assert!((media["streams"][0]["average_frame_rate"].as_f64().unwrap() - 23.976).abs() < 0.001);
        assert_eq!(media["streams"][1]["type"], "Audio");
        assert_eq!(media["streams"][1]["is_default"], true);
        assert_eq!(media["streams"][1]["language"], "fre");
        assert_eq!(media["chapters"][0]["start_seconds"], 0.0);
        assert_eq!(media["chapters"][0]["name"], "Intro");
    }

    #[test]
    fn aspect_ratios_are_named() {
        let ratio = |v: serde_json::Value| super::aspect_ratio(&v);
        assert_eq!(ratio(serde_json::json!({ "display_aspect_ratio": "960:409" })).as_deref(), Some("2.35:1"));
        assert_eq!(ratio(serde_json::json!({ "display_aspect_ratio": "0:1", "width": 1920, "height": 1080 })).as_deref(), Some("16:9"));
        assert_eq!(ratio(serde_json::json!({ "display_aspect_ratio": "2:1" })).as_deref(), Some("2:1"));
    }
}
