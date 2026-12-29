use std::collections::BTreeMap;

use super::Video;

impl Video {
    /// libx264's preset and constant rate factor, as `output` writes them.
    pub(crate) fn quality(&self) -> (String, f64) {
        let args = self.output(None);
        let after = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
        (after("-preset").unwrap_or_else(|| "veryfast".to_owned()), after("-crf").and_then(|c| c.parse().ok()).unwrap_or(23.0))
    }

    /// The settings of a card's encoder by name, as `output` gives them, without the rates, which change as it runs.
    pub(crate) fn settings(&self, bitrate: i64) -> BTreeMap<String, String> {
        let args = self.output(Some(bitrate));
        let pairs = args.as_chunks::<2>().0.iter().map(|[name, value]| (name.trim_start_matches('-').to_owned(), value.clone()));
        let mut settings: BTreeMap<String, String> = pairs.filter(|(name, _)| !["c:v", "b:v", "maxrate", "bufsize", "rc_init_occupancy"].contains(&name.as_str())).collect();
        // The frame a segment starts with is asked as a key frame: it must be one a player can start from.
        match self.encoder.as_str() {
            "h264_nvenc" => drop(settings.insert("forced-idr".to_owned(), "1".to_owned())),
            "h264_qsv" | "h264_amf" => drop(settings.insert("forced_idr".to_owned(), "1".to_owned())),
            _ => {}
        }
        settings
    }

    /// `-c:v` and the settings of `GetEncoderParam`, then the rate of `GetVideoBitrateParam`.
    pub(crate) fn output(&self, bitrate: Option<i64>) -> Vec<String> {
        let o = &self.options;
        let e = self.encoder.as_str();
        let preset = o.encoder_preset.as_deref().filter(|p| !p.is_empty() && *p != "auto");
        let mut args = format!("-c:v {e}");
        if e.starts_with("lib") {
            let presets = [
                "veryslow",
                "slower",
                "slow",
                "medium",
                "fast",
                "faster",
                "veryfast",
                "superfast",
                "ultrafast",
            ];
            let (crf, default) = if e == "libx265" {
                (o.h265_crf, 28)
            } else {
                (o.h264_crf, 23)
            };
            let crf = if (0..=51).contains(&crf) { crf } else { default };
            let preset = preset.filter(|p| presets.contains(p)).unwrap_or("veryfast");
            args += &format!(" -preset {preset} -crf {crf}");
        } else if e.ends_with("_nvenc") {
            let p = match preset {
                Some("veryslow") => "p7",
                Some("slower") => "p6",
                Some("slow") => "p5",
                Some("medium") => "p4",
                Some("fast") => "p3",
                Some("faster") => "p2",
                _ => "p1",
            };
            args += &format!(" -preset {p}");
            if e != "h264_nvenc" {
                args += " -spatial-aq 1 -aq-strength 15";
            }
        } else if e.ends_with("_qsv") {
            let presets = ["veryslow", "slower", "slow", "medium", "fast", "faster", "veryfast"];
            args += &format!(
                " -preset {} -mbbrc 1",
                preset.filter(|p| presets.contains(p)).unwrap_or("veryfast")
            );
        } else if e.ends_with("_amf") {
            let quality = match preset {
                Some("veryslow" | "slower" | "slow") => "quality",
                Some("medium") => "balanced",
                _ => "speed",
            };
            args += &format!(" -quality {quality} -vbaq 1");
            if e == "hevc_amf" {
                args += " -header_insertion_mode gop -gops_per_idr 1";
            }
        }
        // shortcut: VA-API's `-compression_level` needs the Intel iHD driver, which is not detected.
        let low_power = if e.starts_with("hevc") {
            o.enable_intel_low_power_hevc_hw_encoder
        } else {
            o.enable_intel_low_power_h264_hw_encoder
        };
        if low_power && (e.ends_with("_qsv") || e.ends_with("_vaapi")) {
            args += " -low_power 1";
        }
        if let Some(b) = bitrate {
            args += &match e {
                "libx264" | "libx265" => format!(" -maxrate {b} -bufsize {}", b * 2),
                _ if e.ends_with("_qsv") => {
                    let b = if e == "h264_qsv" { b.max(1000) } else { b };
                    format!(" -b:v {b} -maxrate {} -rc_init_occupancy {b} -bufsize {}", b + 1, b * 2)
                }
                _ if e.ends_with("_amf") => {
                    format!(" -rc cbr -qmin 0 -qmax 32 -b:v {b} -maxrate {b} -bufsize {}", b * 2)
                }
                _ if e.ends_with("_vaapi") => format!(" -rc_mode VBR -b:v {b} -maxrate {b} -bufsize {}", b * 2),
                _ => format!(" -b:v {b} -maxrate {b} -bufsize {}", b * 2),
            };
        }
        args.split_whitespace().map(str::to_owned).collect()
    }

}
