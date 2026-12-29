//! The labels and display titles of a track, as Jellyfin writes them (`MediaStream.DisplayTitle`).

use crate::stream::MediaStreamJson;

impl MediaStreamJson {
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
    pub fn title_for_display(&self) -> String {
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

/// Default, External, HearingImpaired, Forced, Undefined, as Jellyfin localizes them for audio and subtitle tracks.
pub fn stream_labels(culture: &str) -> [&'static str; 5] {
    if culture.split('-').next() == Some("fr") {
        ["Par défaut", "Externe", "Malentendants", "Forcé", "Non défini"]
    } else {
        ["Default", "External", "Hearing Impaired", "Forced", "Undefined"]
    }
}

/// C#'s `FirstToUpper`.
fn first_upper(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |c| c.to_uppercase().chain(chars).collect())
}

#[cfg(test)]
mod tests {
    use crate::fixtures::stream;

    #[test]
    fn an_audio_track_reads_language_codec_layout_then_its_flags() {
        let mut track = stream("Audio", None, false, "Unknown");
        track.codec = Some("aac".into());
        track.profile = Some("LC".into());
        track.channel_layout = Some("5.1".into());
        track.language = Some("fra".into());
        track.localized_language = Some("French".into());
        track.is_default = true;
        assert_eq!(track.title_for_display(), "French - AAC - 5.1 - Default");
    }

    #[test]
    fn a_video_track_reads_its_resolution_codec_and_range() {
        let mut track = stream("Video", None, false, "HDR10");
        track.video_range = "HDR";
        track.width = Some(1920);
        track.height = Some(800);
        assert_eq!(track.title_for_display(), "1080p H264 HDR");
    }

    #[test]
    fn an_interlaced_resolution_keeps_its_i_suffix() {
        let mut track = stream("Video", None, true, "SDR");
        track.video_range = "SDR";
        track.width = Some(720);
        track.height = Some(404);
        assert_eq!(track.title_for_display(), "404i H264 SDR");
    }

    #[test]
    fn a_dolby_vision_track_names_its_profile_and_compatibility() {
        let mut track = stream("Video", None, false, "DOVIWithHDR10");
        track.video_range = "HDR";
        track.codec = Some("hevc".into());
        track.width = Some(3840);
        track.height = Some(2160);
        track.dv_profile = Some(8);
        track.dv_bl_signal_compatibility_id = Some(1);
        track.rpu_present_flag = Some(1);
        track.bl_present_flag = Some(1);
        assert_eq!(track.title_for_display(), "4K HEVC Dolby Vision Profile 8.1 (HDR10)");
    }

    #[test]
    fn a_subtitle_without_language_reads_und_then_its_flags() {
        let mut track = stream("Subtitle", None, false, "Unknown");
        track.codec = Some("subrip".into());
        track.is_forced = true;
        track.is_external = true;
        assert_eq!(track.title_for_display(), "Und - Forced - SUBRIP - External");
    }

    #[test]
    fn a_title_keeps_only_the_attributes_it_does_not_repeat() {
        let mut track = stream("Subtitle", None, false, "Unknown");
        track.title = Some("VF Forced".into());
        track.codec = Some("ass".into());
        track.is_forced = true;
        assert_eq!(track.title_for_display(), "VF Forced - Und - ASS");
    }

    #[test]
    fn a_track_of_another_kind_has_no_display_title() {
        assert_eq!(stream("Data", None, false, "Unknown").title_for_display(), "");
    }
}
