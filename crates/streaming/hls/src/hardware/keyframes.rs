use super::Video;

/// Jellyfin's fast motion search for HLS, and no split of the blocks: 4 % less work for 0.1 dB.
pub(crate) const X264_HLS: &str = "subme=0:me_range=16:rc_lookahead=10:me=hex:open_gop=0:partitions=none";

impl Video {
    /// An encoder that ignores `-force_key_frames`: its key frames come only every GOP.
    pub(crate) fn gop_only(&self) -> bool {
        ["qsv", "nvenc", "amf", "rkmpp", "libsvtav1"].iter().any(|k| self.encoder.contains(k))
    }

    /// The encoder's own settings for key frames placed by `-force_key_frames` alone: no GOP, no scene cut, no open GOP.
    pub(crate) fn placed_keyframes(&self) -> Vec<String> {
        let mut args = vec!["-g:v:0".to_owned(), "100000".to_owned()];
        if self.encoder == "libx264" {
            args.extend(["-sc_threshold:v:0", "0"].map(str::to_owned));
            args.extend(["-x264opts:0", X264_HLS].map(str::to_owned));
        }
        if self.encoder == "libx265" {
            args.extend(["-x265-params:0", "no-scenecut=1:no-open-gop=1:no-info=1"].map(str::to_owned));
        }
        args
    }

    /// Jellyfin's `GetHlsVideoKeyFrameArguments`: a key frame every `seconds`, and a GOP of as many frames at `fps`.
    pub(crate) fn keyframes(&self, seconds: f64, fps: Option<f64>) -> Vec<String> {
        let e = self.encoder.as_str();
        let gop_only = self.gop_only();
        let key_only = e == "libx264" || e == "libx265" || e.ends_with("vaapi");
        let mut args = Vec::new();
        if !gop_only {
            args.extend([
                "-force_key_frames:0".to_owned(),
                format!("expr:gte(t,n_forced*{seconds})"),
            ]);
        }
        if e == "libx264" {
            args.extend(["-sc_threshold:v:0", "0"].map(str::to_owned));
            // Jellyfin's fast motion search for HLS: the encoder keeps up with playback on a 4K source.
            args.extend(["-x264opts:0", X264_HLS].map(str::to_owned));
        }
        if e == "libx265" {
            args.extend(["-x265-params:0", "no-scenecut=1:no-open-gop=1:no-info=1"].map(str::to_owned));
        }
        if let (false, Some(fps)) = (key_only, fps) {
            let gop = (seconds * fps).ceil() as i64;
            args.extend([
                "-g:v:0".to_owned(),
                gop.to_string(),
                "-keyint_min:v:0".to_owned(),
                gop.to_string(),
            ]);
        }
        args
    }

}

#[cfg(test)]
mod tests {
    use crate::hardware::Video;

    #[test]
    fn keyframes_of_libx264_and_nvenc() {
        let x264 = Video::software(false);
        assert_eq!(
            x264.keyframes(6.0, Some(25.0)),
            [
                "-force_key_frames:0",
                "expr:gte(t,n_forced*6)",
                "-sc_threshold:v:0",
                "0",
                "-x264opts:0",
                super::X264_HLS
            ]
        );
        let nvenc = Video {
            encoder: "h264_nvenc".into(),
            ..Video::software(false)
        };
        assert_eq!(
            nvenc.keyframes(6.0, Some(25.0)),
            ["-g:v:0", "150", "-keyint_min:v:0", "150"]
        );
        assert!(nvenc.keyframes(6.0, None).is_empty());
    }
}
