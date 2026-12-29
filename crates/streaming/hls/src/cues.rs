//! The span of a film as ffprobe reads it.

use std::ffi::OsString;
use std::path::Path;

use laravel::prelude::*;
use laravel::process::Process;

/// ffprobe's `start_time` and `duration` of `file`, and the pts of its first video packet.
pub(crate) async fn span(ffprobe: &str, file: &Path) -> laravel::Result<(f64, f64, f64)> {
    let args = [
        "-v",
        "error",
        "-select_streams",
        "v:0",
        "-read_intervals",
        "%+#1",
        "-show_entries",
        "packet=pts_time:format=start_time,duration",
        "-of",
        "csv",
    ];
    let out = run(ffprobe, &args, file).await?;
    let number = |prefix: &str, n: usize| {
        out.lines()
            .find_map(|l| l.strip_prefix(prefix))
            .and_then(|l| l.split(',').nth(n)?.parse().ok())
    };
    let start = number("format,", 0).unwrap_or(0.0);
    Ok((
        start,
        number("format,", 1).unwrap_or(0.0),
        number("packet,", 0).unwrap_or(start),
    ))
}

pub(crate) async fn run(ffprobe: &str, args: &[&str], file: &Path) -> laravel::Result<String> {
    let args: Vec<OsString> = [ffprobe]
        .iter()
        .chain(args)
        .chain(larafin_disc::opening(file))
        .map(OsString::from)
        .chain([file.into()])
        .collect();
    let run = Process::new(args).timeout(2.minutes()).run().await?;
    Ok(String::from_utf8_lossy(run.ensure_successful()?.output_bytes()).into_owned())
}
