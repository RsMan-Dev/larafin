//! The `media` a file or a stack of parts is read as: its ffprobe streams, its sidecar subtitles, its runtime and its size.

use laravel::storage;
use serde_json::Value;

use crate::probe::{Probe, media_from_probe, probe};
use larafin_db::{Library, Media, media_file};

/// The `media` of a stack (its first file, the others as `additional_parts`), its runtime, its total size and the title
/// its first file carries, when the library reads those.
pub(crate) async fn media_of(ffprobe: &str, library: &Library, files: &[&str]) -> laravel::Result<(Media, Option<i32>, i64, Option<String>, Probe)> {
    let disk = storage::disk("media")?;
    let options = library.options.as_ref().unwrap_or(&Value::Null);
    let (mut media, mut runtime, mut size, mut title, mut first) = (Media::default(), None::<i32>, 0i64, None, Probe::default());
    for (n, part) in files.iter().enumerate() {
        size += match larafin_disc::kind(part) {
            Some(_) => larafin_disc::size(&larafin_db::disk_file("media", part)?),
            None => disk.size(part).await? as i64,
        };
        let info = probe(ffprobe, &media_file(part)?, true).await.unwrap_or_default();
        let (m, r) = if n == 0 { read_media(ffprobe, part, &info).await } else { media_from_probe(&info, &extension(part)) };
        if n == 0 {
            media = m;
            title = crate::embedded::title(options, &info);
            first = info;
        }
        runtime = runtime.zip(r).map(|(a, b)| a + b).or(runtime.or(r));
    }
    // A single video file's peak bitrates, from its Matroska index; a stack's parts are not one stream, so they have none.
    if files.len() == 1
        && larafin_disc::kind(files[0]).is_none()
        && media.streams.iter().any(|s| s.kind == "Video")
        && let Ok(path) = media_file(files[0])
        && let Some(peaks) = larafin_peaks::read_blocking(path).await
    {
        peaks.apply(&mut media);
    }
    crate::embedded::filter_subtitles(options, &mut media);
    if files.len() > 1 {
        media.duration_ticks = None;
    }
    media.additional_parts = files[1..].iter().map(|f| f.to_string()).collect();
    Ok((media, runtime, size, title, first))
}

/// One file read by ffprobe: its `media`, sidecar subtitles first, and its runtime. An unreadable file is an error.
pub async fn media_of_file(ffprobe: &str, options: &Value, path: &str) -> laravel::Result<(Media, Option<i32>)> {
    let info = probe(ffprobe, &media_file(path)?, true).await?;
    let (mut media, runtime) = read_media(ffprobe, path, &info).await;
    crate::embedded::filter_subtitles(options, &mut media);
    Ok((media, runtime))
}

pub(crate) async fn read_media(ffprobe: &str, path: &str, info: &Probe) -> (Media, Option<i32>) {
    let (mut media, runtime) = media_from_probe(info, &extension(path));
    if let Some(kind) = larafin_disc::kind(path)
        && let Some(title) = larafin_db::disk_file("media", path).ok().and_then(|index| larafin_disc::title(&index))
    {
        crate::disc_media::complete(&mut media, &title, kind);
    }
    crate::sidecar::prepend(&mut media, crate::sidecar::external_subtitles(ffprobe, &larafin_disc::shown(path)).await);
    (media, runtime)
}

pub(crate) fn extension(path: &str) -> String {
    path.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_lowercase())
}
