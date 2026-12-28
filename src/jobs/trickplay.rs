use std::ffi::OsStr;
use std::path::Path;

use laravel::config::Section;
use crate::prelude::*;
use laravel::process::Process;
use laravel::queue::{Queueable, job};
use laravel::str::Uuid;
use serde_json::Value;

use crate::config::transcoding::Transcoding;
use crate::models::{Item, Trickplay};

/// Defaults of Jellyfin's `TrickplayOptions`; the models read them for rows made before the grid was kept.
pub const TILES: i64 = 10;
pub const INTERVAL_MS: i64 = 10_000;

/// The `TrickplayOptions` of the dashboard, read as Jellyfin names them.
pub struct Settings {
    pub widths: Vec<i64>,
    pub interval: i64,
    pub tile_width: i64,
    pub tile_height: i64,
    pub qscale: i64,
    pub jpeg_quality: i64,
    pub threads: i64,
    pub key_frames_only: bool,
}

/// Each setting as stored in the `system` section; an absent or invalid value takes Jellyfin's default.
pub fn settings(system: &Value) -> Settings {
    let o = &system["TrickplayOptions"];
    let positive = |key: &str, default: i64| o[key].as_i64().filter(|v| *v > 0).unwrap_or(default);
    let widths: Vec<i64> = o["WidthResolutions"].as_array().into_iter().flatten().filter_map(Value::as_i64).filter(|w| *w > 0).collect();
    Settings {
        widths: if widths.is_empty() { vec![320] } else { widths },
        interval: positive("Interval", INTERVAL_MS),
        tile_width: positive("TileWidth", TILES),
        tile_height: positive("TileHeight", TILES),
        qscale: o["Qscale"].as_i64().filter(|q| (1..=31).contains(q)).unwrap_or(4),
        jpeg_quality: o["JpegQuality"].as_i64().filter(|q| (1..=100).contains(q)).unwrap_or(90),
        threads: positive("ProcessThreads", 1),
        key_frames_only: o["EnableKeyFrameOnlyExtraction"].as_bool() == Some(true),
    }
}

/// The widths to make: each requested one capped to the video's width and made even, without repeats.
pub fn widths(requested: &[i64], video_width: i64) -> Vec<i64> {
    let mut out: Vec<i64> = Vec::new();
    for w in requested.iter().map(|r| (*r).min(video_width) / 2 * 2).filter(|w| *w > 0) {
        if !out.contains(&w) {
            out.push(w);
        }
    }
    out
}

/// The mjpeg `-qscale:v` (2 best, 31 worst) of a JpegQuality (100 best), for the tiles.
pub fn qscale_of(quality: i64) -> i64 {
    2 + (100 - quality) * 29 / 99
}

/// One ffmpeg run: `pre` options, then `-threads` and the input, then `post` options and the output.
async fn run_ffmpeg(bin: &str, pre: &[&str], input: &Path, post: &[&str], output: &Path, threads: &str) -> laravel::Result<()> {
    let args: Vec<&OsStr> = [bin, "-nostdin", "-v", "error"].into_iter().chain(pre.iter().copied()).chain(["-threads", threads]).chain(crate::scan::disc::opening(input).iter().copied()).chain(["-i"]).map(OsStr::new)
        .chain([input.as_os_str()])
        .chain(post.iter().map(|a| OsStr::new(*a)))
        .chain([output.as_os_str()])
        .collect();
    Process::new(args).timeout(30.minutes()).run().await?.ensure_successful()?;
    Ok(())
}

/// Seek thumbnails: frames every `Interval`, `TileWidth` x `TileHeight` frames per JPEG tile, under `trickplay/{item}/{width}/`.
#[derive(Queueable)]
pub struct GenerateTrickplay {
    pub item_id: Uuid,
}

#[job(timeout = 2.hours())]
impl GenerateTrickplay {
    async fn handle(self, transcoding: Section<Transcoding>) -> laravel::Result<()> {
        let Some(mut item) = Item::query().with(Item::media).filter(Item::id.eq(self.item_id)).first().await? else { return Ok(()) };
        let mut media = item.media_data().cloned().unwrap_or_default();
        let video = media.streams.iter().find(|s| s.kind == "Video").cloned();
        let (Some(video), Some(runtime)) = (video, item.runtime_seconds.filter(|r| *r > 0)) else { return Ok(()) };
        let (w, h) = (video.width.unwrap_or(16).max(1), video.height.unwrap_or(9));
        let system = crate::jellyfin::api::dashboard::section("system", laravel::config().section::<crate::config::server::Server>()).await?;
        let s = settings(&system);
        let widths = widths(&s.widths, w);
        if widths.is_empty() { return Ok(()) }
        let file = item.local_path()?;
        let dir = std::env::temp_dir().join(format!("larafin-trickplay-{}", laravel::str::uuid().simple()));
        std::fs::create_dir_all(&dir)?;
        let (threads, qscale, q2) = (s.threads.to_string(), s.qscale.to_string(), qscale_of(s.jpeg_quality).to_string());
        let tile = format!("tile={}x{},format=yuvj420p", s.tile_width, s.tile_height);
        let disk = laravel::storage::disk("local")?;
        let made: laravel::Result<Vec<Trickplay>> = async {
            let mut out = Vec::new();
            for &width in &widths {
                let height = (width * h / w + 1) / 2 * 2;
                let wdir = dir.join(width.to_string());
                let frames = wdir.join("frames");
                std::fs::create_dir_all(&frames)?;
                // Key frames only is faster but drops every thumbnail of a video with a single key frame; Jellyfin's default decodes all.
                let skip: &[&str] = if s.key_frames_only { &["-skip_frame", "nokey"] } else { &[] };
                let scale = format!("fps=1000/{},scale={width}:{height}:out_range=full,format=yuvj420p", s.interval);
                run_ffmpeg(&transcoding.ffmpeg, skip, &file, &["-an", "-sn", "-vf", scale.as_str(), "-qscale:v", qscale.as_str(), "-start_number", "0"], &frames.join("%d.jpg"), &threads).await?;
                run_ffmpeg(&transcoding.ffmpeg, &["-start_number", "0"], &frames.join("%d.jpg"), &["-vf", tile.as_str(), "-qscale:v", q2.as_str(), "-start_number", "0"], &wdir.join("%d.jpg"), &threads).await?;
                let (mut tiles, mut largest) = (0i64, 0i64);
                while let Ok(bytes) = std::fs::read(wdir.join(format!("{tiles}.jpg"))) {
                    largest = largest.max(bytes.len() as i64);
                    disk.put(&format!("trickplay/{}/{width}/{tiles}.jpg", item.id.simple()), bytes).await?;
                    tiles += 1;
                }
                let count = (i64::from(runtime) * 1000 / s.interval).max(1);
                let bandwidth = largest * 8 * 1000 / (s.interval * s.tile_width * s.tile_height);
                out.push(Trickplay { width, height, count, tiles, bandwidth, tile_width: Some(s.tile_width), tile_height: Some(s.tile_height), interval_ms: Some(s.interval) });
            }
            Ok(out)
        }.await;
        std::fs::remove_dir_all(&dir)?;
        let mut made = made?.into_iter();
        media.trickplay = made.next();
        media.other_trickplays = made.collect();
        item.save_media(media).await?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::{qscale_of, settings, widths};

    fn system(options: &str) -> Value {
        serde_json::from_str(&format!(r#"{{"TrickplayOptions":{options}}}"#)).unwrap()
    }

    #[test]
    fn trickplay_settings_default_when_absent_or_invalid() {
        let d = settings(&Value::Null);
        assert_eq!((d.widths, d.interval, d.tile_width, d.tile_height), (vec![320], 10_000, 10, 10));
        assert_eq!((d.qscale, d.jpeg_quality, d.threads, d.key_frames_only), (4, 90, 1, false));
        let bad = settings(&system(r#"{"Interval":0,"WidthResolutions":[0,-1],"TileWidth":-3,"Qscale":0,"JpegQuality":500,"ProcessThreads":0}"#));
        assert_eq!((bad.widths, bad.interval, bad.tile_width), (vec![320], 10_000, 10));
        assert_eq!((bad.qscale, bad.jpeg_quality, bad.threads), (4, 90, 1));
    }

    #[test]
    fn trickplay_settings_read_the_dashboard() {
        let s = settings(&system(r#"{"Interval":5000,"WidthResolutions":[160,320],"TileWidth":5,"TileHeight":6,"Qscale":2,"JpegQuality":75,"ProcessThreads":4,"EnableKeyFrameOnlyExtraction":true}"#));
        assert_eq!((s.widths, s.interval, s.tile_width, s.tile_height), (vec![160, 320], 5000, 5, 6));
        assert_eq!((s.qscale, s.jpeg_quality, s.threads, s.key_frames_only), (2, 75, 4, true));
    }

    #[test]
    fn trickplay_widths_are_capped_even_and_unique() {
        assert_eq!(widths(&[640], 480), vec![480]);
        assert_eq!(widths(&[321], 321), vec![320]);
        assert_eq!(widths(&[320, 320, 640], 480), vec![320, 480]);
    }

    #[test]
    fn trickplay_jpeg_quality_maps_to_mjpeg_qscale() {
        assert_eq!((qscale_of(100), qscale_of(90), qscale_of(1)), (2, 4, 31));
    }
}
