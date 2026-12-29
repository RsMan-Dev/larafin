use super::Video;
use super::video::Tonemap;

impl Video {
    /// The chain after any drawn subtitle: no larger than `width`×`height`, tone mapped, in the encoder's format.
    // shortcut: VA-API and QSV tone map in software (not `tonemap_vaapi`), and decode and scale there too in the ffmpeg command;
    // AMF does all of it in software, as Jellyfin's Windows-only d3d11va chain is not ported.
    pub(crate) fn chain(&self, width: &str, height: &str, exact: bool) -> String {
        self.chain_on(width, height, exact, false)
    }

    /// The same for the encoder without restarts, which uploads what an encoder takes on its card: the frames leave this chain
    /// in planar 4:2:0, on which it draws a subtitle, or on the card they were decoded and scaled on.
    pub(crate) fn live_chain(&self, width: &str, height: &str) -> String {
        self.chain_on(width, height, false, true)
    }

    fn chain_on(&self, width: &str, height: &str, exact: bool, live: bool) -> String {
        let o = &self.options;
        // GetFixedOutputSize: hardware encoders take at most 4096 a side.
        let side = |asked: &str| {
            if self.hardware() && asked.starts_with('i') {
                "4096".to_owned()
            } else {
                asked.to_owned()
            }
        };
        // The size asked is exact, stretched as Jellyfin's scale; a maximum fits the picture inside it.
        let size = if exact {
            format!("w={width}:h={height}")
        } else {
            format!(
                "w='min(iw,{})':h='min(ih,{})':force_original_aspect_ratio=decrease:force_divisible_by=2",
                side(width),
                side(height)
            )
        };
        // Jellyfin's default when the stored section names none.
        let algorithm = match o.tonemapping_algorithm.as_str() {
            "" => "bt2390",
            a => a,
        };
        let range = match o.tonemapping_range.as_str() {
            r @ ("tv" | "pc") => format!(":range={r}"),
            _ => String::new(),
        };
        let param = if o.tonemapping_param == 0.0 {
            String::new()
        } else {
            format!(":param={}", o.tonemapping_param)
        };
        let (desat, peak) = (o.tonemapping_desat, o.tonemapping_peak);
        let mut chain = Vec::new();
        if self.tonemap != Tonemap::None {
            chain.push(format!(
                "setparams=color_primaries=bt2020:color_trc={}:colorspace=bt2020nc",
                self.transfer
            ));
        } else {
            // GetOverwriteColorPropertiesParam: every frame leaves tagged SDR BT.709.
            chain.push("setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709".to_owned());
        }
        if self.deinterlace {
            // GetSwDeinterlaceFilter with Jellyfin's defaults: yadif, one frame per frame.
            chain.push("yadif=0:-1:0".to_owned());
        }
        if self.cuda_frames {
            let format = if self.tonemap == Tonemap::Cuda {
                ""
            } else {
                ":format=yuv420p"
            };
            chain.push(format!("scale_cuda={size}{format}"));
            if self.tonemap == Tonemap::Cuda {
                chain.push(format!("tonemap_cuda=format=yuv420p:p=bt709:t=bt709:m=bt709:tonemap={algorithm}:peak={peak}:desat={desat}{param}{range}"));
            }
            return chain.join(",");
        }
        let format = if !live && (self.encoder.ends_with("_vaapi") || self.encoder.ends_with("_qsv")) {
            "nv12"
        } else {
            "yuv420p"
        };
        let flags = if self.fast_scale { ":flags=fast_bilinear" } else { "" };
        if live && self.va_frames {
            // HDR leaves the card once scaled: tone mapped in memory at the size of the output, not of the source.
            let hdr = self.tonemap != Tonemap::None;
            chain.push(format!("scale_vaapi={size}:format={}", if hdr { "p010,hwdownload,format=p010" } else { "nv12" }));
            if !hdr {
                if self.encoder.ends_with("_qsv") {
                    chain.push("hwmap=derive_device=qsv,format=qsv".to_owned());
                }
                return chain.join(",");
            }
        } else {
            // Slices scaled side by side: the same picture, sooner. ffmpeg's own default is one thread.
            chain.push(format!("scale={size}{flags}:threads=8"));
        }
        match self.tonemap {
            Tonemap::Placebo => {
                let algorithm = if algorithm == "bt2390" { "bt.2390" } else { algorithm };
                chain.push(format!("hwupload,libplacebo=upscaler=none:downscaler=none:format=yuv420p:tonemapping={algorithm}:peak_detect=0:color_primaries=bt709:color_trc=bt709:colorspace=bt709{range},hwdownload,format=yuv420p"));
            }
            Tonemap::Tonemapx => {
                let format = if self.dovi { "yuv420p" } else { format };
                chain.push(format!("tonemapx=tonemap={algorithm}:desat={desat}:peak={peak}:t=bt709:m=bt709:p=bt709:format={format}{param}{range}"))
            }
            Tonemap::Zscale => {
                // shortcut: ffmpeg's `tonemap` has no BT.2390, Hable stands in; its peak is read from the stream.
                let algorithm = if algorithm == "bt2390" { "hable" } else { algorithm };
                let range = if o.tonemapping_range == "pc" { "pc" } else { "tv" };
                chain.push(format!("zscale=t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=tonemap={algorithm}:desat={desat}{param},zscale=t=bt709:m=bt709:r={range},format={format}"));
            }
            Tonemap::None | Tonemap::Cuda => chain.push(format!("format={format}")),
        }
        chain.join(",")
    }
}

#[cfg(test)]
mod tests {
    use crate::hardware::fixtures::{hdr, options};
    use crate::hardware::{Caps, Video};
    use larafin_db::MediaStream;

    #[test]
    fn software_tone_maps_hdr_with_zscale_when_tonemapx_is_missing() {
        let caps = Caps {
            filters: " zscale tonemap libplacebo ".into(),
            ..Default::default()
        };
        let video = Video::choose(&options("none"), &caps, Some(&hdr()), false, false, false);
        assert_eq!(video.output(None)[..2], ["-c:v", "libx264"]);
        let chain = video.chain("1280", "ih", false);
        assert!(chain.starts_with("setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc,scale=w='min(iw,1280)':h='min(ih,ih)'"), "{chain}");
        assert!(
            chain.ends_with("tonemap=tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p"),
            "{chain}"
        );
    }

    #[test]
    fn dolby_vision_5_is_tone_mapped_and_interlaced_sources_deinterlaced() {
        let caps = Caps {
            filters: " tonemapx ".into(),
            ..Default::default()
        };
        let dovi = MediaStream {
            kind: "Video".into(),
            codec: Some("hevc".into()),
            bit_depth: Some(10),
            dv_profile: Some(5),
            rpu_present_flag: Some(1),
            bl_present_flag: Some(1),
            dv_bl_signal_compatibility_id: Some(0),
            ..Default::default()
        };
        let chain = Video::choose(&options("none"), &caps, Some(&dovi), false, false, false).chain("1280", "ih", false);
        assert!(
            chain.starts_with("setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc,"),
            "{chain}"
        );
        assert!(
            chain.contains("tonemapx=") && chain.contains(":format=yuv420p"),
            "{chain}"
        );
        let interlaced = MediaStream {
            codec: Some("mpeg2video".into()),
            is_interlaced: Some(true),
            ..Default::default()
        };
        let chain = Video::choose(&options("none"), &caps, Some(&interlaced), false, false, false).chain("1280", "ih", false);
        assert!(
            chain.starts_with("setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709,yadif=0:-1:0,"),
            "{chain}"
        );
    }
}
