use std::process::Stdio;

use laravel::cache;
use laravel::http::Streamed;
use laravel::prelude::*;
use larafin_db::Item;
use larafin_link::Links;
use larafin_settings::Transcoding;
use tokio::io::AsyncReadExt;

use crate::hls::{HARDWARE_FAILED, Output, plan};

/// The progressive transcode of `item` for `output`, written to the client as ffmpeg makes it: Jellyfin's answer to
/// `/Videos/{id}/stream` without `Static`. `container` is `mp4`, `ts`, else Matroska.
pub async fn progressive(transcoding: &Transcoding, item: &Item, output: &Output, container: &str) -> laravel::Result<Streamed> {
    let links = laravel::resolve::<Links>().await?;
    let options = crate::hardware::options().await?;
    let mut plan = plan(&links, item, output, &options);
    if !plan.copy_video {
        let caps = crate::hardware::caps(&transcoding.ffmpeg).await?;
        let failed = cache::store("memory")?.has(HARDWARE_FAILED).await?;
        let source = item.media_data().and_then(|m| m.streams.iter().find(|s| s.kind == "Video"));
        plan.video = crate::hardware::Video::choose(&options, &caps, source, plan.hevc, plan.burn.is_some(), failed);
    }
    let file = item.local_path()?;
    let start = output.start_time_ticks.unwrap_or_default() as f64 / 10_000_000.0;
    let args = crate::args::progressive(&transcoding.ffmpeg, &file, &plan, start, container)?;
    let mut child = tokio::process::Command::new(&args[0])
        .args(&args[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()?;
    let mut stdout = child.stdout.take().or_abort(500)?;
    // The child lives as long as the response: a client that leaves drops the stream, which kills ffmpeg.
    let chunks = laravel::stream::stream! {
        let _child = child;
        let mut buf = vec![0u8; 64 * 1024];
        while let Ok(n @ 1..) = stdout.read(&mut buf).await {
            yield buf[..n].to_vec();
        }
    };
    Ok(Streamed::new(chunks))
}
