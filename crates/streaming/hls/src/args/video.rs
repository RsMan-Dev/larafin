//! The picture of a transcode: its filter chain, the burnt subtitle track, and the encoder's output.

use std::ffi::OsString;
use std::path::Path;

use crate::hls::{Plan, text};
use larafin_db::MediaStream;

/// The transcoded video as `[v]`: the filter chain, then the encoder's settings.
pub(crate) fn video_out(args: &mut Vec<OsString>, file: &Path, plan: &Plan) -> laravel::Result<()> {
    args.extend([
        "-filter_complex".into(),
        video_filter(file, plan)?.into(),
        "-map".into(),
        "[v]".into(),
    ]);
    args.extend(plan.video.output(plan.video_bitrate).into_iter().map(OsString::from));
    Ok(())
}

/// The video chain: no larger than asked, tone mapped, in 8-bit 4:2:0, then the burnt subtitle track, then the upload.
fn video_filter(file: &Path, plan: &Plan) -> laravel::Result<String> {
    let size = |v: Option<i64>, source: &str| v.map_or(source.to_owned(), |v| v.to_string());
    let scale = plan.video.chain(&size(plan.width, "iw"), &size(plan.height, "ih"), plan.exact);
    let upload = plan.video.upload();
    let input = format!("[{}]", plan.video_map);
    Ok(match &plan.burn {
        None => format!("{input}{scale}{upload}[v]"),
        // As Jellyfin: the pictures stretched to the scaled video, a DVD's 720x576 canvas over 1080p included.
        Some((track, _)) if !text(track) => format!(
            "{input}{scale}[base];[0:{}][base]scale2ref=w=rw:h=rh[sub][main];[main][sub]overlay=eof_action=pass:repeatlast=0{upload}[v]",
            track.index.unwrap_or_default()
        ),
        Some((track, rank)) => format!("{input}{scale},{}{upload}[v]", drawn(file, track, *rank)?),
    })
}

/// The filter that draws the text `track` of `file`, the `rank`th of its subtitles, on the scaled picture.
pub(crate) fn drawn(file: &Path, track: &MediaStream, rank: usize) -> laravel::Result<String> {
    let (path, rank) = match track.path.as_deref().filter(|_| track.is_external) {
        Some(path) if track.uploaded => (larafin_db::disk_file("local", path)?, String::new()),
        Some(path) => (larafin_db::media_file(path)?, String::new()),
        None => (file.to_owned(), format!(":si={rank}")),
    };
    // A path in an option value in a filtergraph: escaped for each level. libass reads the fonts the file carries.
    let path = escape(&escape(&path.to_string_lossy(), "\\':"), "\\'[],;");
    Ok(format!("subtitles=filename={path}{rank}"))
}

fn escape(value: &str, special: &str) -> String {
    value
        .chars()
        .flat_map(|c| special.contains(c).then_some('\\').into_iter().chain([c]))
        .collect()
}
