//! What a video carries inside its file, read or dropped as the library options say: its title (`EnableEmbeddedTitles`)
//! and its image or text subtitles (`AllowEmbeddedSubtitles`).

use serde_json::Value;

use crate::probe::Probe;
use larafin_db::Media;

pub(crate) const IMAGE_SUBTITLE_CODECS: [&str; 8] = ["hdmv_pgs_subtitle", "pgssub", "dvd_subtitle", "dvdsub", "dvb_subtitle", "dvbsub", "xsub", "vobsub"];

/// A library option as a flag, `default` when absent.
pub(crate) fn flag(options: &Value, key: &str, default: bool) -> bool {
    options[key].as_bool().unwrap_or(default)
}

/// The title the probe found in the file's tags, when the library reads embedded titles.
pub(crate) fn title(options: &Value, info: &Probe) -> Option<String> {
    if !flag(options, "EnableEmbeddedTitles", false) {
        return None;
    }
    info.format.tag("title")
}

/// Drops the internal subtitles the library does not allow: image ones for `AllowText`, text ones for `AllowImage`,
/// both for `AllowNone`. External subtitles stay.
pub(crate) fn filter_subtitles(options: &Value, media: &mut Media) {
    let allow = options["AllowEmbeddedSubtitles"].as_str().unwrap_or("AllowAll");
    let (drop_image, drop_text) = (matches!(allow, "AllowText" | "AllowNone"), matches!(allow, "AllowImage" | "AllowNone"));
    media.streams.retain(|s| {
        if s.kind != "Subtitle" || s.is_external || s.file_name.is_some() {
            return true;
        }
        let codec = s.codec.as_deref().unwrap_or_default().to_ascii_lowercase();
        let image = IMAGE_SUBTITLE_CODECS.contains(&codec.as_str());
        !if image { drop_image } else { drop_text }
    });
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use larafin_db::MediaStream;

    fn subtitle(codec: &str) -> MediaStream {
        MediaStream { kind: "Subtitle".to_owned(), codec: Some(codec.to_owned()), ..Default::default() }
    }

    fn kept(allow: &str) -> Vec<String> {
        let options = json!({ "AllowEmbeddedSubtitles": allow });
        let external = MediaStream { is_external: true, ..subtitle("subrip") };
        let mut media = Media { streams: vec![subtitle("hdmv_pgs_subtitle"), subtitle("subrip"), external], ..Default::default() };
        filter_subtitles(&options, &mut media);
        media.streams.iter().map(|s| s.codec.clone().unwrap_or_default()).collect()
    }

    #[test]
    fn subtitles_follow_the_allowed_kinds() {
        assert_eq!(kept("AllowAll"), ["hdmv_pgs_subtitle", "subrip", "subrip"]);
        assert_eq!(kept("AllowText"), ["subrip", "subrip"]);
        assert_eq!(kept("AllowImage"), ["hdmv_pgs_subtitle", "subrip"]);
        assert_eq!(kept("AllowNone"), ["subrip"]);
        assert_eq!(kept("Unknown").len(), 3);
    }

    #[test]
    fn titles_are_read_only_when_enabled() {
        let parsed = |v: Value| serde_json::from_value::<Probe>(v).unwrap();
        let info = parsed(json!({ "format": { "tags": { "title": " Le Film " } } }));
        assert_eq!(title(&json!({}), &info), None);
        assert_eq!(title(&json!({ "EnableEmbeddedTitles": true }), &info).as_deref(), Some("Le Film"));
        assert_eq!(title(&json!({ "EnableEmbeddedTitles": true }), &parsed(json!({ "format": { "tags": { "title": " " } } }))), None);
    }
}
