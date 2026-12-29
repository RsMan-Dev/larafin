use larafin_db::{MediaStream, video_color_range};

use super::{Caps, Options};

/// How HDR becomes SDR: `tonemap_cuda` and `tonemapx` are jellyfin-ffmpeg's; libplacebo runs on Vulkan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Tonemap {
    None,
    Cuda,
    Placebo,
    Tonemapx,
    Zscale,
}

/// The encoding of the video track; its `Debug` form is part of the segments' cache key.
#[derive(Debug, Clone)]
pub(crate) struct Video {
    pub encoder: String,
    /// Decoded by NVDEC and scaled by `scale_cuda`, the frames staying on the GPU.
    pub(crate) cuda_frames: bool,
    /// Decoded and scaled by VA-API, for its encoder or QSV's, in the encoder without restarts.
    pub(crate) va_frames: bool,
    pub(crate) tonemap: Tonemap,
    /// The transfer of an HDR source, written back by `setparams` before tone mapping.
    pub(crate) transfer: String,
    /// Dolby Vision without a fallback layer (profile 5): `tonemapx` reshapes it from 8-bit 4:2:0 frames.
    pub(crate) dovi: bool,
    /// An interlaced source, deinterlaced first as Jellyfin always does when it encodes one.
    pub(crate) deinterlace: bool,
    /// The software scaler's fast bilinear, for a stream that falls behind real time (`speed`).
    pub fast_scale: bool,
    /// The decoder skips its loop filter, for a stream that falls behind real time (`speed`).
    pub skip_loop_filter: bool,
    pub(crate) options: Options,
}

impl Video {
    pub(crate) fn software(hevc: bool) -> Self {
        Video {
            encoder: (if hevc { "libx265" } else { "libx264" }).to_owned(),
            cuda_frames: false,
            va_frames: false,
            tonemap: Tonemap::None,
            transfer: String::new(),
            dovi: false,
            deinterlace: false,
            fast_scale: false,
            skip_loop_filter: false,
            options: Options::default(),
        }
    }

    pub(crate) fn hardware(&self) -> bool {
        !self.encoder.starts_with("lib")
    }

    /// Whether the encoder without restarts makes this video: a card's H.264, or libx264 at its full quality.
    pub(crate) fn live(&self) -> bool {
        if self.hardware() {
            return self.encoder.starts_with("h264_") && self.tonemap != Tonemap::Placebo;
        }
        self.encoder == "libx264"
            && matches!(self.tonemap, Tonemap::None | Tonemap::Tonemapx | Tonemap::Zscale)
            && !(self.cuda_frames || self.fast_scale || self.skip_loop_filter)
            && self.quality().0 != "ultrafast"
    }

    /// Jellyfin's `GetNumberOfThreads`: the configured count, within the cores; 0 leaves it to ffmpeg.
    pub(crate) fn threads(&self) -> i64 {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get() as i64);
        match self.options.encoding_thread_count {
            ..=0 => 0,
            count if count >= cores => cores,
            count => count,
        }
    }

    /// Jellyfin's `GetH26xOrAv1Encoder`, `GetHardwareVideoDecoder` and the tone mapping its filter chains choose;
    /// `software` after the hardware failed. `burn`: a subtitle is drawn, on frames in memory.
    pub(crate) fn choose(
        options: &Options,
        caps: &Caps,
        source: Option<&MediaStream>,
        hevc: bool,
        burn: bool,
        software: bool,
    ) -> Self {
        let codec = if hevc { "hevc" } else { "h264" };
        let kind = options.hardware_acceleration_type.as_str();
        let hardware = format!("{codec}_{kind}");
        let encoder = if !software
            && options.enable_hardware_encoding
            && matches!(kind, "nvenc" | "vaapi" | "qsv" | "amf")
            && Caps::has(&caps.encoders, &hardware)
        {
            hardware
        } else {
            Video::software(hevc).encoder
        };
        let nvenc = encoder.ends_with("_nvenc");
        let filter = |name: &str| Caps::has(&caps.filters, name);
        // GetInputHdrParam: HLG keeps its transfer, any other HDR (Dolby Vision 5 names none) is read as PQ.
        let range = source.map_or(("SDR", "SDR"), video_color_range);
        let hlg = source.and_then(|s| s.color_transfer.as_deref()) == Some("arib-std-b67") || range.1 == "DOVIWithHLG";
        let transfer = (if hlg { "arib-std-b67" } else { "smpte2084" }).to_owned();
        let depth = source.map_or(8, |s| {
            s.bit_depth.unwrap_or_else(|| {
                let format = s.pixel_format.as_deref().unwrap_or_default();
                if format.contains("10") || format.contains("12") {
                    10
                } else {
                    8
                }
            })
        });
        // IsSwTonemapAvailable: the video range, so Dolby Vision 5 is tone mapped too.
        let hdr = depth >= 10 && range.0 == "HDR";
        let deinterlace = source.and_then(|s| s.is_interlaced) == Some(true);
        let source_codec = source.and_then(|s| s.codec.as_deref()).unwrap_or_default();
        let decodable = options.hardware_decoding_codecs.iter().any(|c| c == source_codec)
            && match (source_codec, depth) {
                (_, ..=8) => true,
                ("hevc", 10) => options.enable_decoding_color_depth10_hevc,
                ("vp9", 10) => options.enable_decoding_color_depth10_vp9,
                ("av1", 10) => true,
                _ => false,
            };
        // shortcut: an interlaced source leaves the GPU path for `yadif` in memory; port `yadif_cuda` if NVENC users meet one.
        let cuda = nvenc && !burn && !deinterlace && decodable && Caps::has(&caps.hwaccels, "cuda");
        // IsHwTonemapAvailable asks EnableTonemapping; IsSwTonemapAvailable tone maps any HDR source.
        let tonemap = if !hdr || (!encoder.starts_with("lib") && !options.enable_tonemapping) {
            Tonemap::None
        } else if cuda && filter("tonemap_cuda") {
            Tonemap::Cuda
        } else if nvenc && filter("libplacebo") && Caps::has(&caps.hwaccels, "vulkan") {
            Tonemap::Placebo
        } else if filter("tonemapx") {
            Tonemap::Tonemapx
        } else if filter("zscale") && filter("tonemap") {
            Tonemap::Zscale
        } else {
            Tonemap::None
        };
        let cuda_frames = cuda && matches!(tonemap, Tonemap::None | Tonemap::Cuda);
        // Dolby Vision 5 is reshaped from the frames as they were decoded: it stays in memory.
        let va = (encoder.ends_with("_vaapi") || encoder.ends_with("_qsv")) && Caps::has(&caps.hwaccels, "vaapi") && filter("scale_vaapi");
        let va_frames = va && !burn && !deinterlace && decodable && !(hdr && range.1 == "DOVI");
        Video {
            encoder,
            cuda_frames,
            va_frames,
            tonemap,
            transfer,
            dovi: hdr && range.1 == "DOVI",
            deinterlace,
            fast_scale: false,
            skip_loop_filter: false,
            options: options.clone(),
        }
    }

}
