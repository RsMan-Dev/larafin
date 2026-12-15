//! The scheduled tasks that download missing subtitles and lyrics through the extensions with the `subtitles` and `lyrics` hooks.

use crate::extensions::calls;
use crate::jellyfin::api::{music, subtitles};
use crate::jobs::task_work::Progress;
use crate::models::{Item, Library, MediaStream};

/// In the libraries with `SubtitleDownloadLanguages`, adds to each movie and episode the subtitles still wanted in those languages.
pub(super) async fn download_subtitles(progress: &mut Progress) -> laravel::Result<()> {
    if crate::extensions::with_hook("subtitles").is_empty() {
        return Ok(());
    }
    let mut items = Vec::new();
    for library in Library::query().get().await? {
        let Some(options) = &library.options else { continue };
        let languages: Vec<String> = options["SubtitleDownloadLanguages"].as_array().into_iter().flatten().filter_map(|l| l.as_str().map(str::to_owned)).collect();
        if languages.is_empty() {
            continue;
        }
        let flag = |key: &str| options[key].as_bool() == Some(true);
        let (embedded, audio) = (flag("SkipIfEmbeddedSubtitlesPresent"), flag("SkipIfAudioTrackMatches"));
        // shortcut: SubtitleInfo carries no hash, so RequirePerfectSubtitleMatch takes the first match, add the hash to the WIT record to honour it.
        for item in Item::query().with(Item::media).filter(Item::library_id.eq(library.id) & Item::kind.is_in(["Movie", "Episode"]) & Item::path.is_not_null()).get().await? {
            items.push((item, languages.clone(), embedded, audio));
        }
    }
    let count = items.len();
    for (index, (mut item, languages, embedded, audio)) in items.into_iter().enumerate() {
        download_missing(&mut item, &languages, embedded, audio).await;
        progress.report(100.0 * (index + 1) as f64 / count as f64).await?;
    }
    Ok(())
}

/// Asks for each language `subtitle_wanted` allows; a failure is logged and the next language goes on.
async fn download_missing(item: &mut Item, languages: &[String], embedded: bool, audio: bool) {
    for language in languages {
        let streams = item.media_data().map(|m| m.streams.as_slice()).unwrap_or_default();
        if !subtitle_wanted(streams, language, embedded, audio) {
            continue;
        }
        if let Err(e) = add_subtitle(item, language).await {
            tracing::warn!(item = %item.id, language = %language, error = ?e, "subtitle download failed");
        }
    }
}

/// Keeps the first match an extension gives for `language` as an external track, then reloads the item's streams.
async fn add_subtitle(item: &mut Item, language: &str) -> laravel::Result<()> {
    let Some((extension, found)) = calls::search_subtitles(item, language).await?.into_iter().next() else { return Ok(()) };
    let Some(file) = calls::fetch_subtitle(&extension, &found.id).await else { return Ok(()) };
    subtitles::keep(item, file.language, file.format.to_ascii_lowercase(), false, false, file.data).await?;
    if let Some(fresh) = Item::query().with(Item::media).filter(Item::id.eq(item.id)).first().await? {
        *item = fresh;
    }
    Ok(())
}

/// Whether a subtitle in `language` is still to download: none is kept for it, and the options do not skip it.
fn subtitle_wanted(streams: &[MediaStream], language: &str, skip_if_embedded: bool, skip_if_audio_matches: bool) -> bool {
    let same = |s: &MediaStream| s.language.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(language));
    if streams.iter().any(|s| s.kind == "Subtitle" && s.is_external && same(s)) {
        return false;
    }
    if skip_if_embedded && streams.iter().any(|s| s.kind == "Subtitle" && !s.is_external && same(s)) {
        return false;
    }
    // Without a default audio track the first one counts.
    let audio = streams.iter().find(|s| s.kind == "Audio" && s.is_default).or_else(|| streams.iter().find(|s| s.kind == "Audio"));
    !skip_if_audio_matches || !audio.is_some_and(same)
}

/// Asks the extensions with the `lyrics` hook for the lyrics of each track that has none.
pub(super) async fn download_lyrics(progress: &mut Progress) -> laravel::Result<()> {
    if crate::extensions::with_hook("lyrics").is_empty() {
        return Ok(());
    }
    let tracks = Item::query().filter(Item::kind.eq("Audio")).get().await?;
    let count = tracks.len();
    for (index, track) in tracks.iter().enumerate() {
        if let Err(e) = download_track_lyrics(track).await {
            tracing::warn!(item = %track.id, error = ?e, "lyrics download failed");
        }
        progress.report(100.0 * (index + 1) as f64 / count as f64).await?;
    }
    Ok(())
}

/// Keeps the lyrics an extension finds for a track without any: `.lrc` when a line is time-stamped, else `.txt`.
async fn download_track_lyrics(track: &Item) -> laravel::Result<()> {
    if music::text_of(track).await?.is_some() {
        return Ok(());
    }
    let Some(text) = calls::find_lyrics(track).await else { return Ok(()) };
    let synced = text.lines().any(|l| l.strip_prefix('[').and_then(|r| r.split_once(':')).is_some_and(|(m, _)| !m.is_empty() && m.bytes().all(|b| b.is_ascii_digit())));
    music::save_lyrics(track.clone(), if synced { "lrc" } else { "txt" }, text.as_bytes()).await
}

#[cfg(test)]
mod tests {
    use super::subtitle_wanted;
    use crate::models::MediaStream;

    fn stream(kind: &str, language: &str, external: bool, default: bool) -> MediaStream {
        MediaStream { kind: kind.into(), language: Some(language.into()), is_external: external, is_default: default, ..Default::default() }
    }

    #[test]
    fn subtitle_wanted_unless_kept_or_skipped() {
        assert!(!subtitle_wanted(&[stream("Subtitle", "fre", true, false)], "fre", false, false));
        assert!(!subtitle_wanted(&[stream("Subtitle", "fre", false, false)], "fre", true, false));
        assert!(subtitle_wanted(&[stream("Subtitle", "fre", false, false)], "fre", false, false));
        assert!(!subtitle_wanted(&[stream("Audio", "fre", false, true)], "fre", false, true));
        assert!(!subtitle_wanted(&[stream("Subtitle", "FRE", true, false)], "fre", false, false));
    }
}
