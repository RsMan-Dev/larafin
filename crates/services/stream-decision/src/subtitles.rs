//! How a subtitle track reaches the client: embedded, external, converted or burnt in.

use serde::{Deserialize, Serialize};

use larafin_media_source::{MediaSourceJson, MediaStreamJson};

use crate::containers::contains_container;
use crate::plan::{Method, eq};

#[derive(Clone, Default, Deserialize, Serialize, laravel::validation::Validate, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
pub struct SubtitleProfile {
    pub format: Option<String>,
    pub method: String,
    pub language: Option<String>,
    pub container: Option<String>,
}

impl SubtitleProfile {
    pub(crate) fn supports_language(&self, language: Option<&str>) -> bool {
        match self.language.as_deref().filter(|l| !l.is_empty()) {
            None => true,
            Some(profile) => {
                contains_container(Some(profile), Some(language.filter(|l| !l.is_empty()).unwrap_or("und")))
            }
        }
    }
}

/// Jellyfin's `GetDefaultSubtitleStreamIndex`: among equally scored tracks, the first an External profile sends as is.
// shortcut: VobSub as .mks is not served, so its profile case is left out; add it with that delivery.
pub(crate) fn default_subtitle(source: &MediaSourceJson, profiles: &[SubtitleProfile]) -> Option<i64> {
    let subs = || source.media_streams.iter().filter(|s| s.kind == "Subtitle" && s.score.is_some());
    let top = subs().filter_map(|s| s.score).max();
    let tied: Vec<&MediaStreamJson> = subs().filter(|s| s.score == top).collect();
    let external = |s: &MediaStreamJson| profiles.iter().any(|p| p.method.eq_ignore_ascii_case("External") && eq(p.format.as_deref(), s.codec.as_deref()));
    tied.iter().find(|s| tied.len() > 1 && external(s)).and_then(|s| s.index).or(source.default_subtitle_stream_index)
}

/// Jellyfin's `MediaStream.IsTextFormat`.
pub(crate) fn is_text_format(format: Option<&str>) -> bool {
    let f = format.unwrap_or_default().to_ascii_lowercase();
    f.contains("microdvd") || !(f.contains("pgs") || f.contains("dvdsub") || f.contains("dvbsub") || f == "sup" || f == "sub")
}

pub(crate) fn converts_to(s: &MediaStreamJson, to: Option<&str>) -> bool {
    let ass = |c: Option<&str>| c.is_some_and(|c| c.eq_ignore_ascii_case("ass") || c.eq_ignore_ascii_case("ssa"));
    s.is_text_subtitle_stream && !ass(s.codec.as_deref()) && !ass(to)
}

pub(crate) fn embed_supported(container: Option<&str>) -> bool {
    container.filter(|c| !c.is_empty()).is_some_and(|c| !contains_container(Some(c), Some("ts,mpegts,mp4")) && contains_container(Some(c), Some("mkv,matroska")))
}

/// Jellyfin's `GetSubtitleProfile`: how a subtitle track reaches the client for this play method.
pub fn subtitle_profile(
    source: &MediaSourceJson, s: &MediaStreamJson, profiles: &[SubtitleProfile], method: Method, container: Option<&str>, protocol: Option<&str>,
) -> SubtitleProfile {
    let language = s.language.as_deref();
    let is = |p: &SubtitleProfile, m: &str| p.method.eq_ignore_ascii_case(m);
    if !s.is_external && (method != Method::Transcode || !eq(protocol, Some("hls"))) {
        let embeds = || {
            profiles.iter().filter(|p| {
                p.supports_language(language) && is(p, "Embed") && contains_container(p.container.as_deref(), container) && (method != Method::Transcode || embed_supported(container))
            })
        };
        let same = embeds().find(|p| s.is_text_subtitle_stream == is_text_format(p.format.as_deref()) && eq(p.format.as_deref(), s.codec.as_deref()));
        if let Some(p) = same.or_else(|| embeds().find(|p| converts_to(s, p.format.as_deref()))) {
            return p.clone();
        }
    }
    let external = |convert: bool| {
        profiles.iter().find(|p| {
            let hls = is(p, "Hls");
            if !(is(p, "External") || hls) || (hls && method != Method::Transcode) || !p.supports_language(language) {
                return false;
            }
            let fits = (is(p, "External") && s.is_text_subtitle_stream == is_text_format(p.format.as_deref())) || (hls && s.is_text_subtitle_stream);
            if !fits {
                return false;
            }
            eq(s.codec.as_deref(), p.format.as_deref())
                || (convert && !source.is_infinite_stream && s.supports_external_stream && converts_to(s, p.format.as_deref()))
        })
    };
    external(false).or_else(|| external(true)).cloned().unwrap_or_else(|| SubtitleProfile { method: "Encode".to_owned(), format: s.codec.clone(), ..SubtitleProfile::default() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::{source, stream};

    fn text_track() -> MediaStreamJson {
        let mut track = stream("Subtitle", None, false, "Unknown");
        track.codec = Some("subrip".into());
        track.is_text_subtitle_stream = true;
        track
    }

    #[test]
    fn a_text_track_is_embedded_when_the_profile_embeds_its_format() {
        let profiles = [SubtitleProfile { method: "Embed".into(), format: Some("subrip".into()), container: Some("mkv".into()), ..Default::default() }];
        let p = subtitle_profile(&source(Vec::new()), &text_track(), &profiles, Method::DirectPlay, Some("mkv"), None);
        assert_eq!(p.method, "Embed");
    }

    #[test]
    fn a_track_without_a_matching_profile_is_encoded() {
        let p = subtitle_profile(&source(Vec::new()), &text_track(), &[], Method::DirectPlay, Some("mkv"), None);
        assert_eq!((p.method.as_str(), p.format.as_deref()), ("Encode", Some("subrip")));
    }

    #[test]
    fn a_profile_without_a_language_supports_every_track() {
        assert!(SubtitleProfile::default().supports_language(Some("fra")));
    }

    #[test]
    fn a_profile_for_one_language_refuses_another() {
        let profile = SubtitleProfile { language: Some("fra".into()), ..Default::default() };
        assert!(profile.supports_language(Some("fra")));
        assert!(!profile.supports_language(Some("eng")));
    }
}
