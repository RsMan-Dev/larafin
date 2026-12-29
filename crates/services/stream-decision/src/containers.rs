//! Jellyfin's container lists: a leading `-` makes a list a blocklist, and a probed list names one container.

use larafin_media_source::csv;

use crate::profile::{DeviceProfile, DirectPlayProfile};

/// Jellyfin's ContainerHelper: a leading `-` turns the list into a blocklist.
pub fn contains_container(profile: Option<&str>, input: Option<&str>) -> bool {
    match profile {
        Some(list) if list.starts_with('-') => contains_list(Some(&list[1..]), true, input),
        _ => contains_list(profile, false, input),
    }
}

pub(crate) fn contains_list(list: Option<&str>, negative: bool, input: Option<&str>) -> bool {
    let Some(input) = input.filter(|s| !s.is_empty()) else {
        return negative;
    };
    let Some(list) = list.filter(|s| !s.is_empty()) else {
        return true;
    };
    let list = csv(list);
    let found = csv(input)
        .iter()
        .any(|i| list.iter().any(|p| p.eq_ignore_ascii_case(i)));
    found != negative
}

/// Jellyfin's `NormalizeMediaSourceFormatIntoSingleContainer`: `mov,mp4,m4a` becomes the one the client plays.
pub(crate) fn single_container(container: Option<&str>, profile: &DeviceProfile, chosen: Option<&DirectPlayProfile>) -> Option<String> {
    let input = container?;
    if !input.contains(',') {
        return Some(input.to_owned());
    }
    let profiles = chosen.map_or(profile.direct_play_profiles.iter().flatten().collect::<Vec<_>>(), |p| vec![p]);
    let found = csv(input).into_iter().find(|f| profiles.iter().any(|p| p.kind.eq_ignore_ascii_case("Video") && p.supports_container(Some(f))));
    Some(found.unwrap_or_else(|| input.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reasons::{AUDIO_CHANNELS_NOT_SUPPORTED, VIDEO_CODEC_NOT_SUPPORTED, reason_names};

    #[test]
    fn containers_and_reasons() {
        assert!(contains_container(Some("mkv,mp4"), Some("mov,mp4")));
        assert!(!contains_container(Some("-mkv"), Some("mkv")));
        assert!(contains_container(None, Some("x")));
        assert!(!contains_container(Some("mkv"), None));
        assert_eq!(
            reason_names(VIDEO_CODEC_NOT_SUPPORTED | AUDIO_CHANNELS_NOT_SUPPORTED),
            ["VideoCodecNotSupported", "AudioChannelsNotSupported"]
        );
    }
}
