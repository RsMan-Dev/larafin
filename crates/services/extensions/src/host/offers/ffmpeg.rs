//! The programs ffmpeg runs for an extension, on an item's file: the one place that starts ffmpeg.

use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use laravel::str::Uuid;
use larafin_db::{Item, media_file};
use larafin_settings::Transcoding;

pub(crate) async fn file_of(item: &str) -> Result<(Item, PathBuf), String> {
    let id = Uuid::parse_str(item).map_err(|e| e.to_string())?;
    let item = Item::query().with(Item::media).find(id).await.map_err(|e| e.to_string())?.ok_or("no such item")?;
    let file = media_file(item.path.as_deref().ok_or("the item has no file")?).map_err(|e| e.to_string())?;
    Ok((item, file))
}

pub(crate) async fn ffmpeg(start: f64, end: f64, file: &std::path::Path, output: &[&str]) -> Result<Vec<u8>, String> {
    let window = [String::from("-ss"), format!("{start:.3}"), String::from("-t"), format!("{:.3}", (end - start).max(0.0))];
    let mut args: Vec<OsString> = window.into_iter().map(OsString::from).collect();
    args.extend(larafin_disc::opening(file).iter().chain(&["-i"]).map(OsString::from));
    args.push(file.into());
    args.extend(output.iter().map(OsString::from));
    Ok(run(args, Vec::new()).await?.stdout)
}

/// ffmpeg with these arguments, `input` written to its standard input; what it wrote, when it succeeded.
pub(crate) async fn run(args: Vec<OsString>, input: Vec<u8>) -> Result<std::process::Output, String> {
    use std::process::Stdio;
    use tokio::io::AsyncWriteExt;
    let program = laravel::config().section::<Transcoding>().ffmpeg.clone();
    let mut child = tokio::process::Command::new(program)
        .args(["-loglevel", "error"])
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut stdin = child.stdin.take().ok_or("no stdin")?;
    // Written while its output is read: ffmpeg blocks on a full pipe as soon as it writes before reading it all.
    // A write it cut short by ending early is no failure: its status says how it went.
    let write = async move { drop(stdin.write_all(&input).await) };
    let both = async { tokio::join!(write, child.wait_with_output()) };
    let ((), done) = tokio::time::timeout(Duration::from_secs(4 * 3600), both).await.map_err(|_| "ffmpeg ran for four hours")?;
    let done = done.map_err(|e| e.to_string())?;
    if !done.status.success() {
        let error = String::from_utf8_lossy(&done.stderr);
        let error = error.trim();
        return Err(error[error.floor_char_boundary(error.len().saturating_sub(2000))..].to_owned());
    }
    Ok(done)
}
