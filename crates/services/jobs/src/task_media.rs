//! The media jobs of Jellyfin's scheduled tasks: the people's photos, the key frames, the chapter images, the segments and the loudness of the audio.

use std::path::Path;

use laravel::cache;
use laravel::db;
use laravel::model::update;
use laravel::prelude::*;
use laravel::process::Process;

use larafin_db::{Item, Library, Person};
use larafin_naming::video::is_video_file;
use larafin_settings::Tmdb;

use crate::task_work::Progress;
use crate::video_frames::VIDEO_KINDS;

/// Drops the people no item credits any more, then asks TMDB a photo for those without one.
pub(crate) async fn refresh_people(tmdb: &Tmdb, progress: &mut Progress) -> laravel::Result<()> {
    // Credits go with their item (foreign key) and people are one row per name, so orphans are all Jellyfin's first pass leaves.
    let credited = || Person::id.is_not_in(db::table("item_person").select(["person_id"]));
    let orphans = Person::query().filter(credited()).get().await?;
    Person::query().filter(credited()).delete().await?;
    laravel::search::sync(&orphans).await?;
    progress.report(66.0).await?;
    // shortcut: no refresh date is kept, so a person TMDB has no photo for is asked again each run (weekly); add one if TMDB complains.
    let mut missing = Person::query().filter(Person::images.is_null()).get().await?;
    let count = missing.len();
    for (index, person) in missing.iter_mut().enumerate() {
        if let Err(e) = larafin_metadata::person_photo(person, tmdb).await {
            tracing::warn!(person = person.name, error = ?e, "TMDB person photo failed");
        }
        progress.report(66.0 + 34.0 * (index + 1) as f64 / count as f64).await?;
    }
    Ok(())
}

/// Reads ahead the key frames HLS cuts copied video on, for every movie and episode file.
pub(crate) async fn keyframe_extraction(ffprobe: &str, progress: &mut Progress) -> laravel::Result<()> {
    let videos = Item::query().filter(Item::kind.is_in(["Movie", "MusicVideo", "Video", "Episode"]) & Item::path.is_not_null()).get().await?;
    let count = videos.len();
    for (index, video) in videos.iter().enumerate() {
        // As Jellyfin, a Matroska index stands for the probe: only unindexed files are read ahead.
        let file = video.local_path().ok().filter(|f| video.path.as_deref().is_some_and(is_video_file) && f.is_file());
        if let Some(file) = file
            && !larafin_hls::indexed(&file).await
            && let Err(e) = larafin_hls::keyframes(ffprobe, video).await
        {
            tracing::warn!(item = %video.id, error = ?e, "key frame extraction failed");
        }
        progress.report(100.0 * (index + 1) as f64 / count as f64).await?;
    }
    Ok(())
}

/// Extracts the chapter images of the videos in the libraries with `EnableChapterImageExtraction`; a video that fails
/// is kept under `chapter-failures:{id}` in the cache, as Jellyfin's `chapter-failures.txt`, and the run goes on.
pub(crate) async fn refresh_chapter_images(ffmpeg: &str, progress: &mut Progress) -> laravel::Result<()> {
    let enabled: Vec<_> = Library::query().get().await?.into_iter()
        .filter(|l| l.options.as_ref().is_some_and(|o| o["EnableChapterImageExtraction"].as_bool() == Some(true))).map(|l| l.id).collect();
    let videos = Item::query().filter(Item::kind.is_in(VIDEO_KINDS) & Item::path.is_not_null() & Item::library_id.is_in(enabled)).get().await?;
    let count = videos.len();
    for (index, video) in videos.iter().enumerate() {
        let key = format!("chapter-failures:{}", video.id);
        match crate::video_frames::extract(video.id, ffmpeg).await {
            Ok(()) => {
                cache::forget(&key).await?;
            }
            Err(e) => {
                tracing::warn!(item = %video.id, error = ?e, "chapter image extraction failed");
                cache::put(&key, e.to_string(), 3650.days()).await?;
            }
        }
        progress.report(100.0 * (index + 1) as f64 / count as f64).await?;
    }
    Ok(())
}

/// Asks the extensions with the `segments` hook for each video's intro, credits...
pub(crate) async fn extract_media_segments(progress: &mut Progress) -> laravel::Result<()> {
    if larafin_extensions::with_hook("segments").is_empty() {
        return Ok(());
    }
    let videos = Item::query().filter(Item::kind.is_in(["Movie", "MusicVideo", "Video", "Episode"]) & Item::path.is_not_null()).get().await?;
    let count = videos.len();
    for (index, video) in videos.iter().enumerate() {
        larafin_extensions::detect_segments(video).await?;
        progress.report(100.0 * (index + 1) as f64 / count as f64).await?;
    }
    Ok(())
}

/// In the libraries with `EnableLUFSScan`, measures the loudness of the albums (of more than one track) and tracks
/// that have no gain; the gain kept is Jellyfin's `-18 - LUFS`. Each library's share goes half to albums, half to tracks.
pub(crate) async fn audio_normalization(ffmpeg: &str, progress: &mut Progress) -> laravel::Result<()> {
    let libraries: Vec<Library> = Library::query().get().await?.into_iter().filter(|l| l.options.as_ref().is_some_and(|o| o["EnableLUFSScan"].as_bool() == Some(true))).collect();
    let share = 100.0 / libraries.len() as f64;
    for (n, library) in libraries.iter().enumerate() {
        let start = share * n as f64;
        let missing = |kind: &str| Item::query().filter(Item::library_id.eq(library.id) & Item::kind.eq(kind.to_owned()) & Item::normalization_gain.is_null());
        let albums = missing("MusicAlbum").get().await?;
        for (index, album) in albums.iter().enumerate() {
            let tracks: Vec<_> = Item::query().filter(Item::parent_id.eq(album.id) & Item::kind.eq("Audio")).get().await?.iter().filter_map(|t| t.local_path().ok()).collect();
            if tracks.len() > 1 {
                let list = std::env::temp_dir().join(format!("larafin-{}.concat", album.id.simple()));
                std::fs::write(&list, tracks.iter().map(|t| format!("file '{}'\n", t.display().to_string().replace('\'', r"'\''"))).collect::<String>())?;
                let lufs = loudness(ffmpeg, &["-f", "concat", "-safe", "0", "-i"], &list).await;
                let _ = std::fs::remove_file(&list);
                save_gain(album.clone(), lufs).await?;
            }
            progress.report(start + share / 2.0 * (index + 1) as f64 / albums.len() as f64).await?;
        }
        let tracks = missing("Audio").get().await?;
        for (index, track) in tracks.iter().enumerate() {
            if let Ok(file) = track.local_path() {
                save_gain(track.clone(), loudness(ffmpeg, &["-i"], &file).await).await?;
            }
            progress.report(start + share / 2.0 * (1.0 + (index + 1) as f64 / tracks.len() as f64)).await?;
        }
    }
    progress.report(100.0).await
}

async fn save_gain(mut item: Item, lufs: Option<f64>) -> laravel::Result<()> {
    if let Some(lufs) = lufs {
        update!(item { normalization_gain: Some(-18.0 - lufs) }).await?;
    }
    Ok(())
}

/// The integrated loudness ffmpeg's ebur128 filter prints in its summary; None when ffmpeg fails or prints none.
async fn loudness(ffmpeg: &str, input: &[&str], file: &Path) -> Option<f64> {
    let mut args: Vec<std::ffi::OsString> = [ffmpeg, "-hide_banner"].iter().chain(input).map(Into::into).collect();
    args.push(file.into());
    args.extend(["-af", "ebur128=framelog=verbose", "-f", "null", "-"].map(Into::into));
    let run = Process::new(args).timeout(1.hours()).run().await.ok()?;
    integrated_lufs(&run.error_output())
}

/// Jellyfin's `^\s+I:\s+(.*?)\s+LUFS`: the summary line, indented, unlike the per-frame lines.
fn integrated_lufs(log: &str) -> Option<f64> {
    log.lines().filter(|l| l.starts_with(char::is_whitespace)).find_map(|l| l.trim_start().strip_prefix("I:")?.trim_start().split_once(" LUFS")?.0.trim().parse().ok())
}

#[cfg(test)]
mod tests {
    #[test]
    fn integrated_lufs_is_read_from_the_summary() {
        let log = "[Parsed_ebur128_0 @ 0x1] t: 0.1 TARGET:-23 LUFS M: -20.0 S:-120.7 I: -19.0 LUFS\n  Integrated loudness:\n    I:         -14.2 LUFS\n    Threshold: -24.5 LUFS\n";
        assert_eq!(super::integrated_lufs(log), Some(-14.2));
        assert_eq!(super::integrated_lufs("nothing"), None);
    }
}
