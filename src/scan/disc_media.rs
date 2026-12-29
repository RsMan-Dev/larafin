//! What a disc tells of itself, put into the application's media record: its chapters and the languages of its tracks.

use larafin_disc::{Kind, Title};

use crate::models::{Chapter, Media};

/// The code ffprobe would give: a DVD has the two-letter one.
fn three_letters(code: &str) -> &str {
    let known = crate::jellyfin::media_stream::LANGUAGES.iter().map(|(codes, ..)| codes);
    known.clone().find(|codes| codes.split(' ').any(|c| c.eq_ignore_ascii_case(code))).and_then(|codes| codes.split(' ').next()).unwrap_or(code)
}

/// What the disc tells of itself and its files do not: its chapters, and the languages of its tracks, in their order.
pub(super) fn complete(media: &mut Media, title: &Title, kind: Kind) {
    let name = if kind == Kind::Dvd { "mpeg" } else { "ts" };
    (media.format, media.container) = (Some(name.to_owned()), Some(name.to_owned()));
    if media.chapters.is_empty() {
        media.chapters = title.chapters.iter().enumerate().map(|(n, &start_seconds)| Chapter { start_seconds, name: Some(format!("Chapter {}", n + 1)), ..Default::default() }).collect();
    }
    for (kind, languages) in [("Audio", &title.audio), ("Subtitle", &title.subtitles)] {
        let tracks = media.streams.iter_mut().filter(|s| s.kind == kind && !s.is_external);
        for (track, language) in tracks.zip(languages).filter(|(t, l)| t.language.is_none() && l.len() > 1) {
            track.language = Some(three_letters(language).to_owned());
        }
    }
}
