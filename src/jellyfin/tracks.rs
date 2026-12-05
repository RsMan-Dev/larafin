//! The tracks a user starts on, as Jellyfin 12 picks them: the remembered choice, else the language preferences.

use std::cmp::Reverse;

use crate::jellyfin::resources::{MediaSourceResource, MediaStreamResource, LANGUAGES};
use crate::models::{Item, User, UserConfiguration, UserItem};

/// Sets the default tracks of a video's sources for this user, from their choice on `item` and its original language.
pub async fn for_user(item: &Item, user: &User, sources: &mut [MediaSourceResource]) -> laravel::Result<()> {
    if sources.is_empty() {
        return Ok(());
    }
    let data = UserItem::first_where(UserItem::user_id.eq(user.id) & UserItem::item_id.eq(item.id)).await?;
    let parent = match (item.kind.as_str(), item.series_id, item.owner_id) {
        ("Episode" | "Season", Some(series), _) => Item::find(series).await?,
        (_, _, Some(owner)) => Item::find(owner).await?,
        _ => None,
    };
    with(item, &user.configuration.clone().unwrap_or_default(), data.as_ref(), parent.as_ref(), sources);
    Ok(())
}

/// `for_user` with the user's data on the item and its parent (series, or owner of an extra) already loaded.
pub fn with(item: &Item, config: &UserConfiguration, data: Option<&UserItem>, parent: Option<&Item>, sources: &mut [MediaSourceResource]) {
    if matches!(item.kind.as_str(), "Audio" | "AudioBook") {
        for source in sources {
            source.default_audio_stream_index = source.media_streams.iter().find(|s| s.kind == "Audio").and_then(|s| s.index).unwrap_or(source.default_audio_stream_index);
        }
        return;
    }
    // GetInheritedOriginalLanguage: a trailer takes its owner's, others their own first.
    let inherited = parent.and_then(|p| p.original_language.as_deref());
    let original = if item.extra_type.as_deref() == Some("Trailer") { inherited } else { item.original_language.as_deref().or(inherited) };
    for source in sources {
        choose(source, config, data, original);
    }
}

/// Sets a video source's default audio and subtitle tracks for this user. As Jellyfin (checked on 10.11), no
/// subtitle choice leaves the index out; -1 is a declined track.
pub fn choose(source: &mut MediaSourceResource, config: &UserConfiguration, data: Option<&UserItem>, original_language: Option<&str>) {
    let streams = &source.media_streams;
    let audio = audio(streams, config, data, original_language.filter(|l| !l.trim().is_empty()));
    let audio_language = streams.iter().find(|s| s.kind == "Audio" && s.index.is_some() && s.index == audio).and_then(|s| s.language.clone());
    let (subtitle, scored) = subtitle(streams, config, data, audio_language.as_deref());
    source.default_subtitle_stream_index = subtitle;
    source.default_audio_stream_index = audio.unwrap_or(-1);
    // SetSubtitleStreamScores: the tracks the mode allows carry their score, which StreamBuilder breaks ties with.
    let preferred = codes(config.subtitle_language_preference.as_deref().unwrap_or_default());
    for s in source.media_streams.iter_mut().filter(|s| s.kind == "Subtitle" && s.index.is_some_and(|i| scored.contains(&i))) {
        s.score = Some(score(s, &preferred));
    }
}

/// The codes a track in this language may carry: its ISO 639-2 codes, then the setting itself.
fn codes(language: &str) -> Vec<String> {
    if language.is_empty() {
        return Vec::new();
    }
    let entry = LANGUAGES.iter().find(|(codes, _, _)| codes.split(' ').any(|c| c.eq_ignore_ascii_case(language)));
    let mut codes: Vec<String> = entry.map(|(codes, _, _)| codes.split(' ').filter(|c| c.len() == 3).map(String::from).collect()).unwrap_or_default();
    if !codes.iter().any(|c| c.eq_ignore_ascii_case(language)) {
        codes.push(language.to_owned());
    }
    codes
}

fn rank(language: Option<&str>, preferred: &[String]) -> Option<usize> {
    language.and_then(|l| preferred.iter().position(|p| p.eq_ignore_ascii_case(l)))
}

fn score(s: &MediaStreamResource, preferred: &[String]) -> i64 {
    let flags = [s.is_forced, s.is_default, s.supports_external_stream, s.is_text_subtitle_stream, s.is_external];
    flags.into_iter().fold(rank(s.language.as_deref(), preferred).map_or(1, |i| 101 - i as i64), |score, on| score * 10 + if on { 2 } else { 1 })
}

fn best(tracks: &[&MediaStreamResource], preferred: &[String], prefer_default: bool) -> Option<i64> {
    let mut sorted = tracks.to_vec();
    sorted.sort_by_key(|s| Reverse(score(s, preferred)));
    let default = sorted.iter().find(|s| s.is_default).filter(|_| prefer_default);
    default.or(sorted.first()).and_then(|s| s.index)
}

fn audio(streams: &[MediaStreamResource], config: &UserConfiguration, data: Option<&UserItem>, original: Option<&str>) -> Option<i64> {
    let tracks: Vec<&MediaStreamResource> = streams.iter().filter(|s| s.kind == "Audio").collect();
    let saved = data.and_then(|d| d.audio_stream_index).map(i64::from).filter(|_| config.remember_audio_selections);
    if let Some(index) = saved.filter(|&i| tracks.iter().any(|s| s.index == Some(i))) {
        return Some(index);
    }
    let preference = config.audio_language_preference.as_deref().unwrap_or_default();
    let by_original = preference.eq_ignore_ascii_case("OriginalLanguage");
    if by_original {
        if config.play_default_audio_track {
            return best(&tracks, &codes(original.unwrap_or_default()), true);
        }
        if let Some(first) = tracks.iter().find(|s| s.is_original) {
            let matches = original.is_none_or(|o| codes(first.language.as_deref().unwrap_or_default()).contains(&codes(o)[0]));
            if matches {
                return first.index;
            }
        }
    }
    let preferred = codes(if by_original { original.unwrap_or(preference) } else { preference });
    best(&tracks, &preferred, config.play_default_audio_track)
}

/// The default subtitle track, and the tracks Jellyfin scores (none when a remembered choice wins).
fn subtitle(streams: &[MediaStreamResource], config: &UserConfiguration, data: Option<&UserItem>, audio_language: Option<&str>) -> (Option<i64>, Vec<i64>) {
    let mode = config.subtitle_mode.as_str();
    let mut tracks: Vec<&MediaStreamResource> = streams.iter().filter(|s| s.kind == "Subtitle").collect();
    let saved = data.and_then(|d| d.subtitle_stream_index).map(i64::from).filter(|_| config.remember_subtitle_selections && mode != "None");
    if let Some(index) = saved {
        // "Only forced" rules out full tracks, so a full track remembered under another mode does not come back.
        if index == -1 || tracks.iter().any(|s| s.index == Some(index) && (mode != "OnlyForced" || s.is_forced)) {
            return (Some(index), Vec::new());
        }
    }
    let preferred = codes(config.subtitle_language_preference.as_deref().unwrap_or_default());
    let matches = |s: &MediaStreamResource| preferred.is_empty() || rank(s.language.as_deref(), &preferred).is_some();
    let undefined = |s: &MediaStreamResource| s.language.as_deref().is_none_or(|l| ["", "und", "unknown", "undetermined", "mul", "zxx"].iter().any(|u| u.eq_ignore_ascii_case(l)));
    tracks.sort_by_key(|s| {
        let (pref, forced) = (matches(s), s.is_forced);
        (Reverse(s.is_external), Reverse(s.is_default), Reverse(!forced && pref), Reverse(forced && pref), rank(s.language.as_deref(), &preferred).unwrap_or(usize::MAX), Reverse(forced && undefined(s)), Reverse(forced))
    });
    let only_forced = || {
        let mut forced: Vec<&&MediaStreamResource> = tracks.iter().filter(|s| s.is_forced && (matches(s) || undefined(s))).collect();
        forced.sort_by_key(|s| (Reverse(matches(s)), Reverse(undefined(s))));
        forced.into_iter().copied().collect::<Vec<_>>()
    };
    let smart_full = mode == "Smart" && !audio_language.is_some_and(|a| preferred.iter().any(|p| p.eq_ignore_ascii_case(a)));
    let allowed: Vec<&MediaStreamResource> = match mode {
        "Default" => tracks.iter().copied().filter(|s| s.is_external || s.is_default || s.is_forced).collect(),
        "Smart" if smart_full => tracks.iter().copied().filter(|s| matches(s)).collect(),
        "Smart" | "OnlyForced" => only_forced(),
        // Jellyfin scores only the full tracks here: its fallback to forced ones never runs (`ToList() ?? ...`).
        "Always" => tracks.iter().copied().filter(|s| !s.is_forced && matches(s)).collect(),
        _ => Vec::new(),
    };
    let chosen = match mode {
        "Always" => allowed.first().copied().or_else(|| only_forced().first().copied()),
        _ => allowed.first().copied(),
    };
    (chosen.and_then(|s| s.index), allowed.iter().filter_map(|s| s.index).collect())
}
