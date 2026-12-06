use laravel::config::Section;
use laravel::prelude::*;
use laravel::process::Process;
use laravel::queue::{Queueable, job};
use laravel::str::Uuid;

use crate::config::transcoding::Transcoding;
use crate::models::{Item, Trickplay};

pub const WIDTH: i64 = 320;
pub const TILES: i64 = 10;
pub const INTERVAL_MS: i64 = 10_000;

/// Seek thumbnails: one frame every 10 s, 10x10 frames per JPEG tile, under `trickplay/{item}/{width}/`.
#[derive(Queueable)]
pub struct GenerateTrickplay {
    pub item_id: Uuid,
}

#[job]
impl GenerateTrickplay {
    async fn handle(self, transcoding: Section<Transcoding>) -> laravel::Result<()> {
        let Some(mut item) = Item::query().with(Item::media).filter(Item::id.eq(self.item_id)).first().await? else { return Ok(()) };
        let mut media = item.media_data().cloned().unwrap_or_default();
        let video = media.streams.iter().find(|s| s.kind == "Video").cloned();
        let (Some(video), Some(runtime)) = (video, item.runtime_seconds.filter(|r| *r > 0)) else { return Ok(()) };
        let (w, h) = (video.width.unwrap_or(16).max(1), video.height.unwrap_or(9));
        let height = (WIDTH * h / w + 1) / 2 * 2;
        let dir = std::env::temp_dir().join(format!("larafin-trickplay-{}", laravel::str::uuid().simple()));
        std::fs::create_dir_all(&dir)?;
        let filter = format!("fps=1000/{INTERVAL_MS},scale={WIDTH}:{height}:out_range=full,tile={TILES}x{TILES},format=yuvj420p");
        let file = item.local_path()?;
        let out = dir.join("%d.jpg");
        let system = crate::jellyfin::api::dashboard::section("system", laravel::config().section::<crate::config::server::Server>()).await?;
        // Key frames only is faster but drops every thumbnail of a video with a single key frame; Jellyfin's default decodes all.
        let skip: &[&str] = if system["TrickplayOptions"]["EnableKeyFrameOnlyExtraction"].as_bool() == Some(true) { &["-skip_frame", "nokey"] } else { &[] };
        let head = [transcoding.ffmpeg.as_str(), "-nostdin", "-v", "error"].into_iter().chain(skip.iter().copied()).chain(["-i"]).collect::<Vec<_>>();
        let tail = ["-an", "-sn", "-vf", &filter, "-q:v", "4", "-start_number", "0"];
        let args: Vec<&std::ffi::OsStr> = head.iter().map(|a| a.as_ref())
            .chain([file.as_os_str()])
            .chain(tail.iter().map(|a| a.as_ref()))
            .chain([out.as_os_str()])
            .collect();
        let result = Process::new(args).timeout(30.minutes()).run().await.and_then(|r| Ok(r.ensure_successful()?));
        let disk = laravel::storage::disk("local")?;
        let (mut tiles, mut largest) = (0i64, 0i64);
        while let Ok(bytes) = std::fs::read(dir.join(format!("{tiles}.jpg"))) {
            largest = largest.max(bytes.len() as i64);
            disk.put(&format!("trickplay/{}/{WIDTH}/{tiles}.jpg", item.id.simple()), bytes).await?;
            tiles += 1;
        }
        std::fs::remove_dir_all(&dir)?;
        result?;
        let count = (i64::from(runtime) * 1000 / INTERVAL_MS).max(1);
        let bandwidth = largest * 8 * 1000 / (INTERVAL_MS * TILES * TILES);
        media.trickplay = Some(Trickplay { width: WIDTH, height, count, tiles, bandwidth });
        item.save_media(media).await?;
        Ok(())
    }
}
