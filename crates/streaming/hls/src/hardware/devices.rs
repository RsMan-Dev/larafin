use serde_json::{Value, json};

use super::Video;
use super::video::Tonemap;

impl Video {
    /// The card the encoder without restarts opens; None when all is made in memory, as for AMF, which finds its own.
    pub(crate) fn card(&self) -> Option<Value> {
        let path = |path: &str| Some(path.to_owned()).filter(|p| !p.is_empty());
        match self.encoder.as_str() {
            "h264_nvenc" => Some(json!({ "device": "cuda", "path": "0", "frames": self.cuda_frames })),
            "h264_vaapi" => Some(json!({ "device": "vaapi", "path": path(&self.options.vaapi_device), "frames": self.va_frames })),
            // On Linux Quick Sync is reached through VA-API, by Intel's driver.
            "h264_qsv" => {
                let path = path(&self.options.qsv_device);
                let options = if path.is_some() { json!({ "driver": "iHD" }) } else { json!({ "driver": "iHD", "vendor_id": "0x8086" }) };
                Some(json!({ "device": "vaapi", "path": path, "options": options, "derive": "qsv", "frames": self.va_frames }))
            }
            _ => None,
        }
    }

    /// The arguments before `-i`: the devices of `GetInputVideoHwaccelArgs` and the decoder of `GetHwaccelType`.
    pub(crate) fn input(&self) -> Vec<String> {
        let device = |path: &str| {
            if path.is_empty() {
                String::new()
            } else {
                format!(":{path}")
            }
        };
        let args = if self.cuda_frames {
            "-init_hw_device cuda=cu:0 -filter_hw_device cu -hwaccel cuda -hwaccel_output_format cuda -noautorotate -hwaccel_flags +unsafe_output -threads 1".to_owned()
        } else if self.tonemap == Tonemap::Placebo {
            "-init_hw_device vulkan=vk -filter_hw_device vk".to_owned()
        } else if self.encoder.ends_with("_vaapi") {
            format!(
                "-init_hw_device vaapi=va{} -filter_hw_device va",
                device(&self.options.vaapi_device)
            )
        } else if self.encoder.ends_with("_qsv") {
            // shortcut: Linux only, as Jellyfin derives QSV from VA-API; Windows' d3d11va is not set up.
            let path = Some(self.options.qsv_device.as_str())
                .filter(|p| !p.is_empty())
                .unwrap_or(",vendor_id=0x8086");
            format!("-init_hw_device vaapi=va:{path},driver=iHD -init_hw_device qsv=qs@va -filter_hw_device qs")
        } else {
            String::new()
        };
        let mut args: Vec<String> = args.split_whitespace().map(str::to_owned).collect();
        if self.skip_loop_filter && !self.cuda_frames {
            args.extend(["-skip_loop_filter", "all"].map(str::to_owned));
        } else if !self.hardware() {
            // The frames no other is made from, as in the live encoder: less work, and no loss that can be seen once scaled.
            args.extend(["-skip_loop_filter", "noref"].map(str::to_owned));
        }
        args
    }

    /// What ends the video chain, after any burnt subtitles: the upload to a VAAPI or QSV encoder's memory.
    pub(crate) fn upload(&self) -> &'static str {
        if self.encoder.ends_with("_vaapi") {
            ",hwupload"
        } else if self.encoder.ends_with("_qsv") {
            ",hwupload=extra_hw_frames=64"
        } else {
            ""
        }
    }

}

#[cfg(test)]
mod tests {
    use crate::hardware::fixtures::{hdr, options};
    use crate::hardware::{Caps, Options, Video};
    use larafin_db::MediaStream;

    #[test]
    fn vaapi_uploads_nv12_and_keeps_hdr_without_tonemapping() {
        let caps = Caps {
            encoders: " h264_vaapi ".into(),
            filters: " zscale tonemap ".into(),
            hwaccels: " vaapi ".into(),
        };
        let video = Video::choose(&options("vaapi"), &caps, Some(&hdr()), false, false, false);
        assert_eq!(
            video.input().join(" "),
            "-init_hw_device vaapi=va:/dev/dri/renderD128 -filter_hw_device va"
        );
        assert_eq!(
            video.chain("iw", "ih", false) + video.upload(),
            "setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709,scale=w='min(iw,4096)':h='min(ih,4096)':force_original_aspect_ratio=decrease:force_divisible_by=2:threads=8,format=nv12,hwupload"
        );
        assert_eq!(
            video.output(Some(4_000_000)).join(" "),
            "-c:v h264_vaapi -rc_mode VBR -b:v 4000000 -maxrate 4000000 -bufsize 8000000"
        );
        let failed = Video::choose(&options("vaapi"), &caps, Some(&hdr()), false, false, true);
        assert!(failed.chain("iw", "ih", false).contains("zscale") && !failed.hardware());
    }

    /// What the encoder without restarts gets for each card: its device, its frames' path, its encoder's settings.
    #[test]
    fn cards_are_given_to_the_encoder_without_restarts() {
        let caps = Caps {
            encoders: " h264_vaapi h264_qsv h264_nvenc h264_amf ".into(),
            filters: " tonemapx scale_vaapi scale_cuda tonemap_cuda ".into(),
            hwaccels: " vaapi cuda ".into(),
        };
        let sdr = MediaStream { codec: Some("h264".into()), bit_depth: Some(8), ..Default::default() };
        let choose = |kind: &str, source: &MediaStream, burn: bool| {
            let options = Options { hardware_decoding_codecs: vec!["h264".into(), "hevc".into()], enable_decoding_color_depth10_hevc: true, enable_tonemapping: true, ..options(kind) };
            Video::choose(&options, &caps, Some(source), false, burn, false)
        };
        let sized = "w='min(iw,{w})':h='min(ih,{h})':force_original_aspect_ratio=decrease:force_divisible_by=2";
        let tagged = "setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709";

        let vaapi = choose("vaapi", &sdr, false);
        assert!(vaapi.live());
        assert_eq!(vaapi.card().unwrap(), serde_json::json!({ "device": "vaapi", "path": "/dev/dri/renderD128", "frames": true }));
        assert_eq!(vaapi.live_chain("{w}", "{h}"), format!("{tagged},scale_vaapi={sized}:format=nv12"));
        assert_eq!(vaapi.settings(4_000_000).into_iter().collect::<Vec<_>>(), [("rc_mode".to_owned(), "VBR".to_owned())]);

        // A subtitle is drawn in memory, on planar frames.
        let drawn = choose("vaapi", &sdr, true);
        assert_eq!(drawn.card().unwrap()["frames"], false);
        assert_eq!(drawn.live_chain("{w}", "{h}"), format!("{tagged},scale={sized}:threads=8,format=yuv420p"));

        let hdr = choose("qsv", &hdr(), false).live_chain("{w}", "{h}");
        assert!(hdr.contains(":format=p010,hwdownload,format=p010,tonemapx=") && hdr.contains(":format=yuv420p"), "{hdr}");
        let qsv = choose("qsv", &sdr, false);
        assert!(qsv.live_chain("{w}", "{h}").ends_with(":format=nv12,hwmap=derive_device=qsv,format=qsv"));
        assert_eq!(qsv.card().unwrap()["derive"], "qsv");
        assert_eq!(qsv.settings(4_000_000)["forced_idr"], "1");
        assert!(!qsv.settings(4_000_000).contains_key("rc_init_occupancy"));

        let nvenc = choose("nvenc", &sdr, false);
        assert!(nvenc.live() && nvenc.live_chain("{w}", "{h}").contains("scale_cuda="));
        assert_eq!(nvenc.settings(4_000_000).into_iter().collect::<Vec<_>>(), [("forced-idr".to_owned(), "1".to_owned()), ("preset".to_owned(), "p1".to_owned())]);
        assert!(choose("amf", &sdr, false).card().is_none());
    }
}
