//! The audio side of a decision: the tracks direct play may switch to, and the bitrate an audio track takes.

use larafin_media_source::{MediaSourceJson, MediaStreamJson};

use crate::plan::{Choice, Plan};
/// Jellyfin's `GetDefaultAudioStream`: the asked track, else the default one, else the first.
pub(crate) fn default_audio(source: &MediaSourceJson, index: Option<i64>) -> Option<&MediaStreamJson> {
    let audio = || source.media_streams.iter().filter(|s| s.kind == "Audio");
    index.filter(|&i| i != -1).and_then(|i| audio().find(|s| s.index == Some(i))).or_else(|| audio().find(|s| s.is_default)).or_else(|| audio().next())
}

pub(crate) fn is_secondary(source: &MediaSourceJson, audio: &MediaStreamJson) -> Option<bool> {
    if audio.is_external {
        return Some(false);
    }
    source.media_streams.iter().find(|s| s.kind == "Audio" && !s.is_external).map(|s| s.index != audio.index)
}

/// The audio tracks direct play may switch to when the client did not pin one.
pub(crate) fn candidates(source: &MediaSourceJson, audio: Option<&MediaStreamJson>, c: &Choice) -> Vec<MediaStreamJson> {
    let all = || source.media_streams.iter().filter(|s| s.kind == "Audio");
    let Some(audio) = audio else { return Vec::new() };
    if c.audio_stream_index.is_some_and(|i| i >= 0) {
        return vec![audio.clone()];
    }
    let defaults = |streams: Vec<&MediaStreamJson>| streams.into_iter().filter(|s| s.is_default).cloned().collect::<Vec<_>>();
    if c.by_language {
        let same = all().filter(|s| s.language == audio.language).collect::<Vec<_>>();
        if !c.by_default {
            return same.into_iter().cloned().collect();
        }
        let preferred = defaults(same);
        return if preferred.is_empty() { defaults(all().collect()) } else { preferred };
    }
    match (c.by_default, audio.is_default) {
        (true, _) | (false, true) => defaults(all().collect()),
        (false, false) => all().cloned().collect(),
    }
}

pub(crate) fn default_audio_bitrate(codec: Option<&str>, channels: Option<i64>) -> i64 {
    let channels = channels.unwrap_or(0);
    let pick = |mono, stereo, surround| if channels < 2 { mono } else if channels >= 6 { surround } else { stereo };
    match codec.map(str::to_ascii_lowercase).as_deref() {
        Some("aac" | "mp3" | "ac3" | "eac3") => pick(128_000, 384_000, 640_000),
        Some("flac" | "alac") => pick(768_000, 1_536_000, 3_584_000),
        _ => 192_000,
    }
}

/// Jellyfin's `GetAudioBitrate`: what the audio may take out of the total bitrate.
pub(crate) fn audio_bitrate(max_total: i64, targets: &[String], audio: Option<&MediaStreamJson>, plan: &Plan) -> i64 {
    let target = targets.first().map(String::as_str);
    let channels = plan.target_audio_channels(target);
    let mut limit = i64::MAX;
    let mut bitrate = 192_000;
    if let Some(a) = audio {
        let other_codec = a.codec.as_deref().is_some_and(|x| !x.is_empty() && !targets.is_empty() && !targets.iter().any(|t| t.eq_ignore_ascii_case(x)));
        bitrate = match (channels, a.channels) {
            (Some(t), Some(ch)) if ch > t => default_audio_bitrate(target, Some(t)),
            (Some(_), Some(ch)) if other_codec => default_audio_bitrate(target, Some(ch)),
            _ => a.bit_rate.unwrap_or_else(|| default_audio_bitrate(target, channels)),
        };
        if a.channels == Some(1) && a.bit_rate.unwrap_or(0) < 64_000 {
            limit = 64_000;
        }
    }
    if max_total > 0 {
        let steps = [(640_000, 128_000), (2_000_000, 384_000), (3_000_000, 448_000), (4_000_000, 640_000), (5_000_000, 768_000), (10_000_000, 1_536_000), (15_000_000, 2_304_000), (20_000_000, 3_584_000)];
        bitrate = bitrate.min(steps.iter().find(|(total, _)| max_total <= *total).map_or(7_168_000, |(_, b)| *b));
    }
    bitrate.min(limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{choice, source, stream};
    use crate::profile::DeviceProfile;

    fn track(index: i64, codec: &str, is_default: bool) -> MediaStreamJson {
        let mut s = stream("Audio", None, false, "Unknown");
        s.index = Some(index);
        s.codec = Some(codec.into());
        s.is_default = is_default;
        s
    }

    #[test]
    fn the_asked_audio_track_is_the_default_one_when_it_exists() {
        let src = source(vec![track(1, "aac", false), track(2, "ac3", true)]);
        assert_eq!(default_audio(&src, Some(1)).and_then(|a| a.index), Some(1));
    }

    #[test]
    fn without_an_asked_track_the_default_track_is_the_one_chosen() {
        let src = source(vec![track(1, "aac", false), track(2, "ac3", true)]);
        assert_eq!(default_audio(&src, None).and_then(|a| a.index), Some(2));
    }

    #[test]
    fn a_file_without_audio_has_no_default_audio() {
        assert!(default_audio(&source(Vec::new()), None).is_none());
    }

    #[test]
    fn a_track_is_secondary_when_another_track_comes_first() {
        let src = source(vec![track(1, "aac", true), track(2, "ac3", false)]);
        assert_eq!(is_secondary(&src, &track(2, "ac3", false)), Some(true));
    }

    #[test]
    fn an_external_track_is_never_secondary() {
        let src = source(vec![track(1, "aac", true)]);
        let mut external = track(2, "ac3", false);
        external.is_external = true;
        assert_eq!(is_secondary(&src, &external), Some(false));
    }

    #[test]
    fn without_a_default_flag_every_track_is_a_candidate() {
        let src = source(vec![track(1, "aac", false), track(2, "ac3", false)]);
        let profile = DeviceProfile::default();
        assert_eq!(candidates(&src, Some(&track(1, "aac", false)), &choice(&profile)).len(), 2);
    }

    #[test]
    fn a_default_track_is_the_only_candidate_when_the_request_asks_for_defaults() {
        let src = source(vec![track(1, "aac", false), track(2, "ac3", true)]);
        let profile = DeviceProfile::default();
        let mut request = choice(&profile);
        request.by_default = true;
        let found = candidates(&src, Some(&track(2, "ac3", true)), &request);
        assert_eq!(found.iter().map(|a| a.index).collect::<Vec<_>>(), [Some(2)]);
    }

    #[test]
    fn a_file_without_audio_has_no_candidates() {
        let profile = DeviceProfile::default();
        assert!(candidates(&source(Vec::new()), None, &choice(&profile)).is_empty());
    }

    #[test]
    fn stereo_aac_takes_384_kbit_and_surround_640() {
        assert_eq!(default_audio_bitrate(Some("aac"), Some(2)), 384_000);
        assert_eq!(default_audio_bitrate(Some("aac"), Some(6)), 640_000);
    }

    #[test]
    fn a_codec_without_a_table_takes_192_kbit_and_mono_aac_128() {
        assert_eq!(default_audio_bitrate(Some("opus"), Some(2)), 192_000);
        assert_eq!(default_audio_bitrate(Some("aac"), Some(1)), 128_000);
    }

    #[test]
    fn without_an_audio_track_or_a_total_the_bitrate_is_192_kbit() {
        assert_eq!(audio_bitrate(0, &["aac".to_owned()], None, &Plan::default()), 192_000);
    }
}
