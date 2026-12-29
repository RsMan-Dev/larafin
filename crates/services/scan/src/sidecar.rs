//! Subtitle files beside a video, found and named as Jellyfin's `SubtitleResolver` and `ExternalPathParser` do.

use laravel::storage;
use laravel::stream::TryStreamExt;

use larafin_db::{Media, MediaStream, media_file};
use larafin_media_source::{LANGUAGES, terminology_code};

/// Jellyfin's `SubtitleFileExtensions`, plus the VobSub index it probes in place of the `.sub`.
pub(crate) const EXTENSIONS: [&str; 10] = ["ass", "mks", "sami", "smi", "srt", "ssa", "sub", "sup", "vtt", "idx"];

/// What a subtitle file name says after the video's name: `.fr.forced` is French and forced.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct PathInfo {
    pub language: Option<String>,
    pub title: Option<String>,
    pub is_default: bool,
    pub is_forced: bool,
    pub is_hearing_impaired: bool,
}

/// `ExternalPathParser.ParseFile`: the dot-separated words, read from the right.
pub(crate) fn parse(extra: &str) -> PathInfo {
    let (mut info, mut title, mut rest) = (PathInfo::default(), String::new(), extra);
    while let Some(cut) = rest.rfind('.') {
        let (slice, word) = (&rest[cut..], rest[cut + 1..].to_lowercase());
        rest = &rest[..cut];
        if word.contains("default") {
            info.is_default = true;
        } else if word.contains("foreign") || word.contains("forced") {
            info.is_forced = true;
        } else {
            match language_code(&word) {
                Some(code) if info.language.is_none() => info.language = Some(code),
                // "hi" is Hindi only while no other language comes; then it means hearing impaired.
                Some(code) if info.language.as_deref() == Some("hin") => (info.is_hearing_impaired, info.language) = (true, Some(code)),
                _ if ["cc", "hi", "sdh"].contains(&word.as_str()) => info.is_hearing_impaired = true,
                _ => title.insert_str(0, slice),
            }
        }
    }
    info.title = title.get(1..).filter(|t| !t.is_empty()).map(str::to_owned);
    info
}

/// `FindLanguageInfo` then `GetLanguageCode`: a language name or code as its ISO 639-2/T code.
/// shortcut: only the cultures of `LANGUAGES`, not .NET's whole list; add rows when a file name is missed.
pub(crate) fn language_code(word: &str) -> Option<String> {
    let (codes, _, _) = LANGUAGES.iter().find(|(codes, _, en)| en.eq_ignore_ascii_case(word) || codes.split(' ').any(|c| c == word))?;
    codes.split(' ').next().map(terminology_code)
}

/// `GetExternalFiles`: the sorted `siblings` whose name is the video's, alone or followed by a dot, with a subtitle extension.
pub(crate) fn subtitle_files(video: &str, siblings: &[String]) -> Vec<(String, PathInfo)> {
    let split = |path: &str| {
        let name = path.rsplit('/').next().unwrap_or(path);
        name.rsplit_once('.').map_or((name.to_owned(), String::new()), |(stem, ext)| (stem.to_owned(), ext.to_lowercase()))
    };
    let (prefix, _) = split(video);
    let has = |path: &str| siblings.iter().any(|s| s == path);
    siblings.iter().filter(|s| *s != video).filter_map(|path| {
        let (stem, ext) = split(path);
        let pair = |other: &str| format!("{}.{other}", &path[..path.len() - ext.len() - 1]);
        // A VobSub `.sub` is read through its `.idx`, and an `.idx` without its `.sub` cannot be read.
        let vobsub_skip = (ext == "sub" && has(&pair("idx"))) || (ext == "idx" && !has(&pair("sub")));
        let extra = stem.get(prefix.len()..).filter(|_| stem.get(..prefix.len()).is_some_and(|p| p.eq_ignore_ascii_case(&prefix)))?;
        (EXTENSIONS.contains(&ext.as_str()) && !vobsub_skip && (extra.is_empty() || extra.starts_with('.'))).then(|| (path.clone(), parse(extra)))
    }).collect()
}

/// The subtitle tracks of the files beside `video` (a `media` disk path), numbered from 0 as Jellyfin does.
pub(crate) async fn external_subtitles(ffprobe: &str, video: &str) -> Vec<MediaStream> {
    let dir = video.rsplit_once('/').map_or("", |(dir, _)| dir);
    let Ok(disk) = storage::disk("media") else { return Vec::new() };
    let mut siblings: Vec<String> = disk.files(dir).try_collect().await.unwrap_or_default();
    siblings.sort();
    let mut out = Vec::new();
    for (path, info) in subtitle_files(video, &siblings) {
        let Ok(file) = media_file(&path) else { continue };
        let probe = match super::probe(ffprobe, &file, false).await {
            Ok(probe) => probe,
            Err(e) => {
                tracing::warn!(path, error = ?e, "external subtitle probe failed");
                continue;
            }
        };
        let streams: Vec<MediaStream> = crate::probe::media_from_probe(&probe, "").0.streams.into_iter().filter(|s| s.kind != "Subtitle" || s.codec.is_some()).collect();
        let single = streams.len() == 1;
        for mut s in streams.into_iter().filter(|s| s.kind == "Subtitle") {
            if single {
                s.is_default = info.is_default;
                s.is_forced |= info.is_forced;
                s.is_hearing_impaired = Some(info.is_hearing_impaired || s.is_hearing_impaired == Some(true));
            }
            s.index = Some(out.len() as i64);
            s.is_external = true;
            s.path = Some(path.clone());
            s.title = s.title.filter(|t| !t.is_empty()).or_else(|| info.title.clone());
            s.language = s.language.filter(|l| !l.is_empty()).or_else(|| info.language.clone());
            out.push(s);
        }
    }
    out
}

/// Puts the external tracks first and moves the file's own after them, as Jellyfin's `FFProbeVideoInfo` numbers them.
pub(crate) fn prepend(media: &mut Media, externals: Vec<MediaStream>) {
    let shift = externals.len() as i64;
    for s in &mut media.streams {
        s.index = s.index.map(|i| i + shift);
    }
    media.streams.splice(0..0, externals);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_read_as_jellyfin_does() {
        let named = |language: &str| PathInfo { language: Some(language.into()), ..Default::default() };
        assert_eq!(parse(".fr"), named("fra"));
        assert_eq!(parse(".fre.forced"), PathInfo { is_forced: true, ..named("fra") });
        assert_eq!(parse(".English.sdh.default"), PathInfo { is_default: true, is_hearing_impaired: true, ..named("eng") });
        assert_eq!(parse(".fr.hi"), PathInfo { is_hearing_impaired: true, ..named("fra") });
        assert_eq!(parse(".Commentary.en"), PathInfo { title: Some("Commentary".into()), ..named("eng") });
        let siblings = ["films/Delta (2004).fr.srt", "films/Delta (2004).mkv", "films/Delta (2004)-trailer.srt", "films/delta (2004).sub", "films/delta (2004).idx", "films/Delta (2004).nfo"]
            .map(String::from);
        let found: Vec<_> = subtitle_files("films/Delta (2004).mkv", &siblings).into_iter().map(|(p, _)| p).collect();
        assert_eq!(found, ["films/Delta (2004).fr.srt", "films/delta (2004).idx"]);
    }

    #[test]
    fn external_tracks_come_first() {
        let track = |index: i64| MediaStream { index: Some(index), ..Default::default() };
        let mut media = Media { streams: vec![track(0), track(1)], ..Default::default() };
        prepend(&mut media, vec![MediaStream { is_external: true, ..track(0) }]);
        assert_eq!(media.streams.iter().map(|s| (s.index, s.is_external)).collect::<Vec<_>>(), [(Some(0), true), (Some(1), false), (Some(2), false)]);
    }
}
