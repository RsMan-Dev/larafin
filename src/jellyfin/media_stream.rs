//! The tracks of a media source as Jellyfin sends them (`MediaStream`), with the labels clients show.

use serde::Serialize;

use crate::jellyfin::resources::{opt_f32, TEXT_SUBTITLE_CODECS};
use crate::models::MediaStream;

#[derive(Clone, Serialize)]
#[serde(rename_all = "PascalCase")]
pub struct MediaStreamResource {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<i64>,
    #[serde(rename = "Type")]
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codec: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    pub is_default: bool,
    pub is_forced: bool,
    pub is_external: bool,
    pub is_hearing_impaired: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub uploaded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channels: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel_layout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bit_rate: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bit_depth: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<i64>,
    #[serde(serialize_with = "opt_f32", skip_serializing_if = "Option::is_none")]
    pub average_frame_rate: Option<f64>,
    #[serde(serialize_with = "opt_f32", skip_serializing_if = "Option::is_none")]
    pub real_frame_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(serialize_with = "opt_f32", skip_serializing_if = "Option::is_none")]
    pub level: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pixel_format: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_primaries: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_space: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_transfer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub aspect_ratio: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ref_frames: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_base: Option<String>,
    pub is_interlaced: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(rename = "IsAVC", skip_serializing_if = "Option::is_none")]
    pub is_avc: Option<bool>,
    pub display_title: String,
    pub is_text_subtitle_stream: bool,
    pub supports_external_stream: bool,
    pub video_range: &'static str,
    pub video_range_type: &'static str,
    pub audio_spatial_format: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_anamorphic: Option<bool>,
    #[serde(serialize_with = "opt_f32", skip_serializing_if = "Option::is_none")]
    pub reference_frame_rate: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub localized_default: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub localized_external: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub localized_hearing_impaired: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub localized_forced: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub localized_undefined: Option<&'static str>,
    /// No track is stored as the original one, so this is always false.
    pub is_original: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub localized_language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub localized_original: Option<String>,
    /// Set by playback: how a client gets the track (External, Encode).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery_method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_external_url: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub codec_tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dv_version_major: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dv_version_minor: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dv_profile: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dv_level: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rpu_present_flag: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub el_present_flag: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bl_present_flag: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dv_bl_signal_compatibility_id: Option<i64>,
    #[serde(rename = "Hdr10PlusPresentFlag", skip_serializing_if = "Option::is_none")]
    pub hdr10_plus_present_flag: Option<bool>,
    /// Set for the subtitle tracks the user's mode allows, as Jellyfin's SetSubtitleStreamScores.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<i64>,
}

/// ISO 639-2 (bibliographic and terminology), then 639-1 codes; French and English names.
pub(crate) const LANGUAGES: &[(&str, &str, &str)] = &[
    ("eng en", "Anglais", "English"), ("fre fra fr", "Français", "French"), ("ger deu de", "Allemand", "German"),
    ("spa es", "Espagnol", "Spanish"), ("ita it", "Italien", "Italian"), ("por pt", "Portugais", "Portuguese"),
    ("jpn ja", "Japonais", "Japanese"), ("chi zho zh", "Chinois", "Chinese"), ("kor ko", "Coréen", "Korean"),
    ("rus ru", "Russe", "Russian"), ("ara ar", "Arabe", "Arabic"), ("hin hi", "Hindi", "Hindi"),
    ("dut nld nl", "Néerlandais", "Dutch"), ("pol pl", "Polonais", "Polish"), ("tur tr", "Turc", "Turkish"),
    ("swe sv", "Suédois", "Swedish"), ("nor nob no nn", "Norvégien", "Norwegian"), ("dan da", "Danois", "Danish"),
    ("fin fi", "Finnois", "Finnish"), ("gre ell el", "Grec", "Greek"), ("heb he", "Hébreu", "Hebrew"),
    ("hun hu", "Hongrois", "Hungarian"), ("cze ces cs", "Tchèque", "Czech"), ("rum ron ro", "Roumain", "Romanian"),
    ("tha th", "Thaï", "Thai"), ("vie vi", "Vietnamien", "Vietnamese"), ("ind id", "Indonésien", "Indonesian"),
    ("ukr uk", "Ukrainien", "Ukrainian"), ("cat ca", "Catalan", "Catalan"), ("per fas fa", "Persan", "Persian"),
    ("hrv hr", "Croate", "Croatian"), ("srp sr", "Serbe", "Serbian"), ("bul bg", "Bulgare", "Bulgarian"),
    ("slo slk sk", "Slovaque", "Slovak"), ("slv sl", "Slovène", "Slovenian"), ("lav lv", "Letton", "Latvian"),
    ("lit lt", "Lituanien", "Lithuanian"), ("est et", "Estonien", "Estonian"), ("ice isl is", "Islandais", "Icelandic"),
];

/// The name of a track's language in the UI culture's language when French, else English; unknown codes stay.
pub(crate) fn language_name(code: &str, culture: &str) -> String {
    let french = culture.split('-').next() == Some("fr");
    match LANGUAGES.iter().find(|(codes, _, _)| codes.split(' ').any(|c| c == code)) {
        Some((_, fr, en)) => (if french { fr } else { en }).to_string(),
        None => code.to_owned(),
    }
}

/// Default, External, HearingImpaired, Forced, Undefined, as Jellyfin localizes them for audio and subtitle tracks.
fn stream_labels(culture: &str) -> [&'static str; 5] {
    if culture.split('-').next() == Some("fr") {
        ["Par défaut", "Externe", "Malentendants", "Forcé", "Non défini"]
    } else {
        ["Default", "External", "Hearing Impaired", "Forced", "Undefined"]
    }
}

impl MediaStreamResource {
    /// Adds the labels clients show in track menus, derived from the stored probe.
    pub fn new(s: &MediaStream, culture: &str) -> Self {
        let (video_range, video_range_type) = video_color_range(s);
        let video = s.kind == "Video";
        let subtitle = s.kind == "Subtitle";
        let labels = matches!(s.kind.as_str(), "Audio" | "Subtitle").then(|| stream_labels(culture));
        let text = TEXT_SUBTITLE_CODECS.contains(&s.codec.as_deref().unwrap_or_default());
        let codec = s.codec.as_deref().unwrap_or_default().to_ascii_lowercase();
        let image = codec.contains("pgs") || codec.contains("dvdsub") || codec.contains("vobsub") || codec == "sup";
        let language = s.language.as_deref().map(terminology_code);
        let localized_language = language.as_deref().filter(|_| !video).and_then(english_name).map(str::to_owned);
        let layout = s.channel_layout.as_deref().map(|l| l.split('(').next().unwrap_or(l).to_owned());
        let mut out = Self {
            index: s.index,
            kind: s.kind.clone(),
            codec: s.codec.clone(),
            language,
            title: s.title.clone(),
            file_name: s.file_name.clone(),
            mime_type: s.mime_type.clone(),
            is_default: s.is_default,
            is_forced: s.is_forced,
            is_external: s.is_external,
            is_hearing_impaired: s.is_hearing_impaired.unwrap_or(false),
            uploaded: s.uploaded,
            channels: s.channels,
            channel_layout: layout,
            bit_rate: s.bit_rate,
            bit_depth: s.bit_depth,
            sample_rate: s.sample_rate,
            width: s.width,
            height: s.height,
            average_frame_rate: s.average_frame_rate,
            real_frame_rate: s.real_frame_rate,
            profile: s.profile.clone(),
            level: s.level,
            pixel_format: s.pixel_format.clone(),
            color_primaries: s.color_primaries.clone(),
            color_space: s.color_space.clone(),
            color_transfer: s.color_transfer.clone(),
            aspect_ratio: s.aspect_ratio.clone().filter(|_| video),
            ref_frames: s.ref_frames,
            time_base: s.time_base.clone(),
            is_interlaced: s.is_interlaced.unwrap_or(false),
            path: s.path.clone(),
            // ffprobe reports is_avc for H.264 only; Jellyfin omits the null for every other codec.
            // shortcut: an Annex B H.264 stream (MPEG-TS) is reported true here, false by ffprobe; store is_avc if a profile needs it.
            is_avc: (video && s.codec.as_deref() == Some("h264")).then_some(true),
            display_title: String::new(),
            is_text_subtitle_stream: text,
            // Jellyfin's StreamSupportsExternalStream: external files, text, PGS and VobSub tracks.
            supports_external_stream: s.is_external || (subtitle && (text || image)),
            video_range,
            video_range_type,
            audio_spatial_format: match (s.kind == "Audio", s.profile.as_deref().map(str::to_lowercase)) {
                (true, Some(p)) if p.contains("dolby atmos") => "DolbyAtmos",
                (true, Some(p)) if p.contains("dts:x") => "DTSX",
                _ => "None",
            },
            is_anamorphic: video.then_some(false),
            reference_frame_rate: s.average_frame_rate.filter(|r| *r < 1000.0).or(s.real_frame_rate).filter(|_| video),
            localized_default: labels.map(|l| l[0]),
            localized_external: labels.map(|l| l[1]),
            localized_hearing_impaired: subtitle.then(|| labels.map(|l| l[2])).flatten(),
            localized_forced: subtitle.then(|| labels.map(|l| l[3])).flatten(),
            localized_undefined: subtitle.then(|| labels.map(|l| l[4])).flatten(),
            is_original: s.is_original,
            localized_language,
            localized_original: (s.kind == "Audio").then(|| "Original".to_owned()),
            delivery_method: None,
            delivery_url: None,
            is_external_url: None,
            codec_tag: s.codec_tag.clone(),
            dv_version_major: s.dv_version_major,
            dv_version_minor: s.dv_version_minor,
            dv_profile: s.dv_profile,
            dv_level: s.dv_level,
            rpu_present_flag: s.rpu_present_flag,
            el_present_flag: s.el_present_flag,
            bl_present_flag: s.bl_present_flag,
            dv_bl_signal_compatibility_id: s.dv_bl_signal_compatibility_id,
            hdr10_plus_present_flag: s.hdr10_plus_present_flag,
            score: None,
        };
        out.display_title = out.title_for_display();
        out
    }

    /// `VideoDoViTitle`: "Dolby Vision Profile 8.1 (HDR10)" for a track with a base layer and its RPU.
    fn dovi_title(&self) -> Option<String> {
        let profile = self.dv_profile.filter(|p| matches!(p, 4 | 5 | 7 | 8 | 9 | 10))?;
        (self.rpu_present_flag == Some(1) && self.bl_present_flag == Some(1)).then_some(())?;
        let compat = self.dv_bl_signal_compatibility_id.unwrap_or_default();
        let number = if compat > 0 { format!("{profile}.{compat}") } else { profile.to_string() };
        let base = match compat { 1 | 6 => " (HDR10)", 2 => " (SDR)", 4 => " (HLG)", _ => "" };
        Some(format!("Dolby Vision Profile {number}{base}"))
    }

    /// Jellyfin 12.4's `MediaStream.DisplayTitle`: the track's attributes, after its title when it has one.
    fn title_for_display(&self) -> String {
        let code = self.language.as_deref().filter(|l| !l.is_empty());
        let language = code.map(|l| first_upper(self.localized_language.as_deref().unwrap_or(l)));
        let label = |on: bool, localized: Option<&str>, fallback: &str| on.then(|| localized.filter(|l| !l.is_empty()).unwrap_or(fallback).to_owned());
        let codec = self.codec.as_deref().filter(|c| !c.is_empty());
        let (attributes, separator): (Vec<String>, &str) = match self.kind.as_str() {
            "Audio" => {
                let special = code.is_some_and(|l| ["mis", "mul", "und", "zxx"].iter().any(|c| l.eq_ignore_ascii_case(c)));
                let profile = self.profile.as_deref().filter(|p| !p.is_empty() && !p.eq_ignore_ascii_case("lc")).map(str::to_owned);
                let friendly = codec.map(|c| match c.to_ascii_lowercase().as_str() { "ac3" => "Dolby Digital".into(), "eac3" => "Dolby Digital+".into(), "dca" => "DTS".into(), _ => c.to_uppercase() });
                let channels = self.channel_layout.as_deref().filter(|l| !l.is_empty()).map(first_upper).or(self.channels.map(|n| format!("{n} ch")));
                let flags = [label(self.is_default, self.localized_default, "Default"), label(self.is_external, self.localized_external, "External"), label(self.is_original, self.localized_original.as_deref(), "Original")];
                ([language.filter(|_| !special), profile.or(friendly), channels].into_iter().chain(flags).flatten().collect(), " - ")
            }
            "Video" => {
                let range = self.dovi_title().or_else(|| (self.video_range != "Unknown").then(|| self.video_range.to_owned()));
                ([self.resolution_text().map(str::to_owned), codec.map(str::to_uppercase), range].into_iter().flatten().collect(), " ")
            }
            "Subtitle" => {
                let language = language.or_else(|| Some(self.localized_undefined.filter(|l| !l.is_empty()).unwrap_or("Und").to_owned()));
                let flags = [
                    label(self.is_hearing_impaired, self.localized_hearing_impaired, "Hearing Impaired"),
                    label(self.is_default, self.localized_default, "Default"),
                    label(self.is_forced, self.localized_forced, "Forced"),
                    codec.map(str::to_uppercase),
                    label(self.is_external, self.localized_external, "External"),
                ];
                ([language].into_iter().chain(flags).flatten().collect(), " - ")
            }
            _ => return String::new(),
        };
        match self.title.as_deref().filter(|t| !t.is_empty()) {
            Some(title) => {
                let lower = title.to_lowercase();
                attributes.iter().filter(|a| !lower.contains(&a.to_lowercase())).fold(title.to_owned(), |t, a| format!("{t} - {a}"))
            }
            None => attributes.join(separator),
        }
    }

    /// Jellyfin's `GetResolutionText`, from the coded width and height.
    fn resolution_text(&self) -> Option<&'static str> {
        let (w, h, i) = (self.width?, self.height?, self.is_interlaced);
        let p = |interlaced: &'static str, progressive: &'static str| Some(if i { interlaced } else { progressive });
        match w {
            ..=256 if h <= 144 => p("144i", "144p"),
            ..=426 if h <= 240 => p("240i", "240p"),
            ..=640 if h <= 360 => p("360i", "360p"),
            ..=682 if h <= 384 => p("384i", "384p"),
            ..=720 if h <= 404 => p("404i", "404p"),
            ..=854 if h <= 480 => p("480i", "480p"),
            ..=960 if h <= 544 => p("540i", "540p"),
            ..=1024 if h <= 576 => p("576i", "576p"),
            ..=1280 if h <= 962 => p("720i", "720p"),
            ..=2560 if h <= 1440 => p("1080i", "1080p"),
            ..=4096 if h <= 3072 => Some("4K"),
            ..=8192 if h <= 6144 => Some("8K"),
            _ => None,
        }
    }
}

/// C#'s `FirstToUpper`.
fn first_upper(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

/// ISO 639-2/B codes and their 639-2/T twin: Jellyfin sends a stream's language as the latter ("fre" becomes "fra").
const BIBLIOGRAPHIC: [(&str, &str); 20] = [
    ("tib", "bod"), ("cze", "ces"), ("wel", "cym"), ("ger", "deu"), ("gre", "ell"), ("baq", "eus"), ("per", "fas"), ("fre", "fra"), ("arm", "hye"), ("ice", "isl"),
    ("geo", "kat"), ("mac", "mkd"), ("mao", "mri"), ("may", "msa"), ("bur", "mya"), ("dut", "nld"), ("rum", "ron"), ("slo", "slk"), ("alb", "sqi"), ("chi", "zho"),
];

/// A stream language as Jellyfin's `MediaStreamRepository` reads it back: the 639-2/T code of a 639-2/B one.
pub(crate) fn terminology_code(code: &str) -> String {
    BIBLIOGRAPHIC.iter().find(|(b, _)| b.eq_ignore_ascii_case(code)).map_or_else(|| code.to_owned(), |(_, t)| (*t).to_owned())
}

/// Jellyfin 12.4's `GetLanguageDisplayName`: the English name, whatever the UI culture; None for an unknown code.
/// shortcut: only the languages of `LANGUAGES` are named; add rows when a library shows a raw code.
pub(crate) fn english_name(code: &str) -> Option<&'static str> {
    LANGUAGES.iter().find(|(codes, _, en)| en.eq_ignore_ascii_case(code) || codes.split(' ').any(|c| c.eq_ignore_ascii_case(code))).map(|(_, _, en)| *en)
}

/// Jellyfin's `MediaStream.GetVideoColorRange`: (VideoRange, VideoRangeType) from the transfer and the Dolby Vision record.
pub fn video_color_range(s: &MediaStream) -> (&'static str, &'static str) {
    if s.kind != "Video" {
        return ("Unknown", "Unknown");
    }
    let is = |value: &Option<String>, expected: &str| value.as_deref().is_some_and(|v| v.eq_ignore_ascii_case(expected));
    let (pq, hlg) = (is(&s.color_transfer, "smpte2084"), is(&s.color_transfer, "arib-std-b67"));
    let base = if pq || hlg { "HDR" } else { "SDR" };
    let hdr10_plus = s.hdr10_plus_present_flag == Some(true);
    let compat = s.dv_bl_signal_compatibility_id;
    let flagged = s.rpu_present_flag == Some(1) && s.bl_present_flag == Some(1) && matches!(compat, Some(0 | 1 | 2 | 4 | 6));
    let tagged = ["dovi", "dvh1", "dvhe", "dav1"].iter().any(|t| is(&s.codec_tag, t));
    if !(flagged && matches!(s.dv_profile, Some(5 | 7 | 8 | 10)) || tagged) {
        return match (pq, hlg) {
            (true, _) => ("HDR", if hdr10_plus { "HDR10Plus" } else { "HDR10" }),
            (_, true) => ("HDR", "HLG"),
            _ => ("SDR", "SDR"),
        };
    }
    let range = match (s.dv_profile, compat) {
        (Some(5), _) | (Some(10), Some(0)) => ("HDR", "DOVI"),
        (Some(8 | 10), Some(1)) => ("HDR", "DOVIWithHDR10"),
        (Some(8 | 10), Some(4)) => ("HDR", "DOVIWithHLG"),
        (Some(8 | 10), Some(2)) => ("SDR", "DOVIWithSDR"),
        (Some(8 | 10), _) => (base, "DOVIInvalid"),
        (Some(7), _) => ("HDR", "DOVIWithEL"),
        _ => ("SDR", "SDR"),
    };
    let transfer = match range.1 {
        "DOVIWithHDR10" | "DOVIWithEL" => Some("smpte2084"),
        "DOVIWithHLG" => Some("arib-std-b67"),
        _ => None,
    };
    if transfer.is_some_and(|t| !is(&s.color_space, "bt2020nc") || !is(&s.color_transfer, t) || !is(&s.color_primaries, "bt2020")) {
        return (base, "DOVIInvalid");
    }
    match range.1 {
        "DOVIWithHDR10" if hdr10_plus => ("HDR", "DOVIWithHDR10Plus"),
        "DOVIWithEL" if hdr10_plus => ("HDR", "DOVIWithELHDR10Plus"),
        _ => range,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(kind: &str, codec: &str) -> MediaStream {
        MediaStream { kind: kind.into(), codec: Some(codec.into()), ..Default::default() }
    }

    #[test]
    fn tracks_read_as_jellyfin_sends_them() {
        let audio = MediaStream { language: Some("fre".into()), profile: Some("LC".into()), channel_layout: Some("5.1(side)".into()), channels: Some(6), is_default: true, ..stream("Audio", "aac") };
        let a = MediaStreamResource::new(&audio, "fr-FR");
        assert_eq!((a.language.as_deref(), a.channel_layout.as_deref()), (Some("fra"), Some("5.1")));
        assert_eq!(a.display_title, "French - AAC - 5.1 - Par défaut");
        let dts = MediaStream { title: Some("VF DTS".into()), channels: Some(6), ..stream("Audio", "dca") };
        assert_eq!(MediaStreamResource::new(&dts, "en-US").display_title, "VF DTS - 6 ch");
        let srt = MediaStream { language: Some("fre".into()), is_forced: true, is_external: true, ..stream("Subtitle", "subrip") };
        let s = MediaStreamResource::new(&srt, "en-US");
        assert_eq!(s.display_title, "French - Forced - SUBRIP - External");
        assert!(s.supports_external_stream);
        let pgs = MediaStreamResource::new(&stream("Subtitle", "PGSSUB"), "en-US");
        assert_eq!((pgs.display_title.as_str(), pgs.supports_external_stream), ("Undefined - PGSSUB", true));
        let video = MediaStream { width: Some(1920), height: Some(800), ..stream("Video", "h264") };
        let v = MediaStreamResource::new(&video, "en-US");
        assert_eq!((v.display_title.as_str(), v.supports_external_stream), ("1080p H264 SDR", false));
        assert_eq!((v.is_avc, MediaStreamResource::new(&stream("Video", "hevc"), "en-US").is_avc), (Some(true), None));
    }

    #[test]
    fn dolby_vision_ranges_follow_jellyfin() {
        let pq = |profile: i64, compat: i64| MediaStream {
            dv_profile: Some(profile), dv_bl_signal_compatibility_id: Some(compat), rpu_present_flag: Some(1), bl_present_flag: Some(1),
            color_transfer: Some("smpte2084".into()), color_space: Some("bt2020nc".into()), color_primaries: Some("bt2020".into()),
            width: Some(3840), height: Some(2160), ..stream("Video", "hevc")
        };
        let p81 = MediaStreamResource::new(&pq(8, 1), "en-US");
        assert_eq!((p81.video_range, p81.video_range_type), ("HDR", "DOVIWithHDR10"));
        assert_eq!(p81.display_title, "4K HEVC Dolby Vision Profile 8.1 (HDR10)");
        assert_eq!(video_color_range(&MediaStream { hdr10_plus_present_flag: Some(true), ..pq(8, 1) }), ("HDR", "DOVIWithHDR10Plus"));
        assert_eq!(video_color_range(&MediaStream { color_primaries: Some("bt709".into()), ..pq(8, 1) }), ("HDR", "DOVIInvalid"));
        assert_eq!(video_color_range(&MediaStream { color_transfer: None, ..pq(5, 0) }), ("HDR", "DOVI"));
        assert_eq!(video_color_range(&MediaStream { color_transfer: None, ..pq(8, 2) }), ("SDR", "DOVIWithSDR"));
        assert_eq!(video_color_range(&MediaStream { rpu_present_flag: None, hdr10_plus_present_flag: Some(true), ..pq(8, 1) }), ("HDR", "HDR10Plus"));
        assert_eq!(video_color_range(&MediaStream { color_transfer: Some("arib-std-b67".into()), ..stream("Video", "hevc") }), ("HDR", "HLG"));
    }
}
