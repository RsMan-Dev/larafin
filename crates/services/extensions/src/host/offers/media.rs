//! Frames of an item: the pictures of a stretch of it, a strip of them one per step, and a sheet of a video.

use std::ffi::OsString;

use larafin_db::video_color_range;

use super::ffmpeg::{ffmpeg, file_of, run};
use crate::bindings::larafin::extension::types::Frame;
use crate::host::state::State;

/// Frames one `frames` call returns at most: 72 bytes each.
pub(crate) const MAX_FRAMES: f64 = 100_000.0;

impl State {
    pub(crate) async fn frames(&mut self, item: String, start_seconds: f64, end_seconds: f64, rate: f64) -> Result<Vec<Frame>, String> {
        self.allow("media")?;
        if !(rate.is_finite() && rate > 0.0 && start_seconds.is_finite() && end_seconds.is_finite()) {
            return Err("the window and the rate must be finite, the rate above 0".into());
        }
        if (end_seconds - start_seconds) * rate > MAX_FRAMES {
            return Err(format!("more than {MAX_FRAMES} frames asked"));
        }
        let (_, file) = file_of(&item).await?;
        let filter = format!("fps={rate},scale=9:8:flags=area,format=gray");
        let raw = ffmpeg(start_seconds, end_seconds, &file, &["-an", "-sn", "-vf", &filter, "-f", "rawvideo", "-"]).await?;
        Ok(raw.as_chunks::<72>().0.iter().enumerate().map(|(i, pixels)| frame(start_seconds + i as f64 / rate, pixels)).collect())
    }

    pub(crate) async fn frame_strip(&mut self, item: String, step: f64, width: u32) -> Result<(Vec<u8>, u32), String> {
        self.allow("media")?;
        let (item, file) = file_of(&item).await?;
        let hdr = item.media_data().and_then(|m| m.streams.iter().find(|s| s.kind == "Video")).is_some_and(|v| video_color_range(v).0 == "HDR");
        let step = if step.is_finite() { step.max(1.0) } else { 10.0 };
        let seconds = f64::from(item.runtime_seconds.filter(|s| *s > 0).ok_or("the item has no duration")?);
        let width = width.clamp(32, 640) / 2 * 2;
        // A sheet of them stays under JPEG's 65 535 pixels a side.
        let count = ((seconds / step).ceil() as u32).clamp(1, 600_000 / width);
        // One concat entry per picture, read from its keyframe only: the whole video in one pass where decoding it all takes an hour.
        let path = file.to_string_lossy().replace('\'', r"'\''");
        if path.contains(['\n', '\r']) {
            return Err("the file's name breaks an ffmpeg list".into());
        }
        let list: String = (0..count)
            .map(|i| f64::from(i) * step)
            .map(|at| format!("file 'file:{path}'\ninpoint {at:.3}\noutpoint {:.3}\nduration {step}\n", at + 0.5))
            .collect();
        // A keyframe lies a little before its position: rounding puts it back in its own slot.
        let mut filter = format!("setpts={step}*round(PTS*TB/{step})/TB,fps=1/{step}:round=near,scale={width}:-2");
        if hdr {
            filter.push_str(",zscale=t=linear:npl=100,format=gbrpf32le,tonemap=hable:desat=0,zscale=p=bt709:t=bt709:m=bt709:r=tv");
        }
        // One picture a second for the encoder; AV1 keeps what neighbours share: about 170 KB an hour at 160 pixels.
        filter.push_str(",format=yuv420p,settb=1,setpts=N,fps=1");
        let args = ["-skip_frame", "nokey", "-f", "concat", "-safe", "0", "-protocol_whitelist", "file,pipe", "-i", "pipe:0", "-progress", "pipe:2", "-map", "0:v:0", "-an", "-sn", "-vf", &filter, "-frames:v", &count.to_string(), "-c:v", "libsvtav1", "-preset", "6", "-crf", "40", "-f", "webm", "-"];
        let done = run(args.iter().map(OsString::from).collect(), list.into_bytes()).await?;
        // The pictures made, not the ones asked for: the last position may lie past the video's end.
        let made = String::from_utf8_lossy(&done.stderr).lines().rev().find_map(|l| l.strip_prefix("frame=")?.trim().parse().ok()).unwrap_or(count);
        Ok((done.stdout, made))
    }

    pub(crate) async fn video_sheet(&mut self, video: Vec<u8>, count: u32, columns: u32) -> Result<Vec<u8>, String> {
        self.allow("media")?;
        let count = count.clamp(1, 10_000);
        let columns = columns.clamp(1, count);
        let tile = format!("tile={columns}x{}", count.div_ceil(columns));
        let args = ["-f", "webm", "-i", "pipe:0", "-vf", &tile, "-frames:v", "1", "-q:v", "6", "-f", "image2", "-c:v", "mjpeg", "-"];
        Ok(run(args.iter().map(OsString::from).collect(), video).await?.stdout)
    }
}

/// dHash of a 9×8 grey frame: each bit says whether a pixel is darker than its right neighbour.
pub(crate) fn frame(seconds: f64, pixels: &[u8]) -> Frame {
    let mut hash = 0u64;
    for row in 0..8 {
        for col in 0..8 {
            let at = row * 9 + col;
            hash = hash << 1 | u64::from(pixels[at] < pixels[at + 1]);
        }
    }
    let luma = (pixels.iter().map(|&p| u32::from(p)).sum::<u32>() / pixels.len() as u32) as u8;
    Frame { seconds, hash, luma }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_frame_hash_compares_neighbours() {
        let mut pixels = [0u8; 72];
        for row in 0..8 {
            pixels[row * 9 + 8] = 255;
        }
        let frame = super::frame(1.0, &pixels);
        assert_eq!(frame.hash, 0x0101_0101_0101_0101);
        assert_eq!(frame.luma, 28);
    }
}
