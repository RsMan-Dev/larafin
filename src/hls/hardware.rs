//! The video encoder, its device arguments, filter chain and settings, as Jellyfin's `EncodingHelper` picks them from
//! the `encoding` section of `/System/Configuration`; HDR is tone mapped to SDR (BT.709) by what this ffmpeg offers.

use std::ffi::OsString;

use std::collections::BTreeMap;

use laravel::cache;
use laravel::prelude::*;
use laravel::process::Process;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::config::server::Server;
use crate::jellyfin::api::dashboard;
use crate::models::MediaStream;
use crate::models::video_color_range;

/// The fields of Jellyfin's `EncodingOptions` that shape an encoding.
#[derive(Debug, Clone, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
pub struct Options {
    pub hardware_acceleration_type: String,
    pub enable_hardware_encoding: bool,
    pub vaapi_device: String,
    pub qsv_device: String,
    pub enable_tonemapping: bool,
    pub tonemapping_algorithm: String,
    pub tonemapping_range: String,
    pub tonemapping_desat: f64,
    pub tonemapping_peak: f64,
    pub tonemapping_param: f64,
    pub h264_crf: i64,
    pub h265_crf: i64,
    pub encoder_preset: Option<String>,
    pub hardware_decoding_codecs: Vec<String>,
    pub enable_decoding_color_depth10_hevc: bool,
    pub enable_decoding_color_depth10_vp9: bool,
    pub enable_intel_low_power_h264_hw_encoder: bool,
    pub enable_intel_low_power_hevc_hw_encoder: bool,
    pub allow_hevc_encoding: bool,
    pub allow_av1_encoding: bool,
    /// -1 for all the cores.
    #[serde(default = "all_threads")]
    pub encoding_thread_count: i64,
    pub enable_throttling: bool,
    #[serde(default = "throttle_delay")]
    pub throttle_delay_seconds: i64,
    pub enable_segment_deletion: bool,
    /// Seconds of segments kept behind the one asked for; 720 when unset.
    pub segment_keep_seconds: i64,
    /// Where segments go instead of the transcode dir when set.
    pub transcoding_temp_path: Option<String>,
}

fn all_threads() -> i64 {
    -1
}

fn throttle_delay() -> i64 {
    180
}

/// The `encoding` section as stored over Jellyfin's defaults; one the fields do not fit encodes in software.
pub async fn options() -> laravel::Result<Options> {
    // Only the `system` section reads the server's identity.
    let server = Server {
        id: String::new(),
        name: String::new(),
    };
    let mut section = dashboard::section("encoding", &server).await?;
    // A stored null is no setting: the field keeps its default instead of failing the whole section.
    if let Some(fields) = section.as_object_mut() {
        fields.retain(|_, v| !v.is_null());
    }
    Ok(serde_json::from_value(section).unwrap_or_else(|error| {
        tracing::warn!(%error, "encoding settings unreadable, software defaults used");
        Options::default()
    }))
}

/// What `ffmpeg -encoders`, `-filters` and `-hwaccels` list, as Jellyfin's `MediaEncoder` reads them at start.
#[derive(Debug, Clone, Default, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Caps {
    encoders: String,
    filters: String,
    hwaccels: String,
}

impl Caps {
    fn has(list: &str, name: &str) -> bool {
        list.split_whitespace().any(|w| w == name)
    }
}

/// The lists of `ffmpeg`, read once a day.
pub async fn caps(ffmpeg: &str) -> laravel::Result<Caps> {
    let ffmpeg = ffmpeg.to_owned();
    cache::store("memory")?
        .remember(&format!("hls.ffmpeg-caps.{ffmpeg}"), 1.days(), || async move {
            let mut lists = Vec::new();
            for flag in ["-encoders", "-filters", "-hwaccels"] {
                let run = Process::new([ffmpeg.as_str(), "-hide_banner", flag].map(OsString::from))
                    .timeout(30.seconds())
                    .run()
                    .await?;
                lists.push(run.output().into_owned());
            }
            let [encoders, filters, hwaccels] = <[String; 3]>::try_from(lists).unwrap_or_default();
            Ok(Caps {
                encoders,
                filters,
                hwaccels,
            })
        })
        .await
}

/// How HDR becomes SDR: `tonemap_cuda` and `tonemapx` are jellyfin-ffmpeg's; libplacebo runs on Vulkan.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tonemap {
    None,
    Cuda,
    Placebo,
    Tonemapx,
    Zscale,
}

/// Jellyfin's fast motion search for HLS, and no split of the blocks: 4 % less work for 0.1 dB.
pub const X264_HLS: &str = "subme=0:me_range=16:rc_lookahead=10:me=hex:open_gop=0:partitions=none";

/// The encoding of the video track; its `Debug` form is part of the segments' cache key.
#[derive(Debug, Clone)]
pub struct Video {
    pub encoder: String,
    /// Decoded by NVDEC and scaled by `scale_cuda`, the frames staying on the GPU.
    cuda_frames: bool,
    /// Decoded and scaled by VA-API, for its encoder or QSV's, in the encoder without restarts.
    va_frames: bool,
    tonemap: Tonemap,
    /// The transfer of an HDR source, written back by `setparams` before tone mapping.
    transfer: String,
    /// Dolby Vision without a fallback layer (profile 5): `tonemapx` reshapes it from 8-bit 4:2:0 frames.
    dovi: bool,
    /// An interlaced source, deinterlaced first as Jellyfin always does when it encodes one.
    deinterlace: bool,
    /// The software scaler's fast bilinear, for a stream that falls behind real time (`speed`).
    pub fast_scale: bool,
    /// The decoder skips its loop filter, for a stream that falls behind real time (`speed`).
    pub skip_loop_filter: bool,
    options: Options,
}

impl Video {
    pub fn software(hevc: bool) -> Self {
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

    pub fn hardware(&self) -> bool {
        !self.encoder.starts_with("lib")
    }

    /// Whether the encoder without restarts makes this video: a card's H.264, or libx264 at its full quality.
    pub fn live(&self) -> bool {
        if self.hardware() {
            return self.encoder.starts_with("h264_") && self.tonemap != Tonemap::Placebo;
        }
        self.encoder == "libx264"
            && matches!(self.tonemap, Tonemap::None | Tonemap::Tonemapx | Tonemap::Zscale)
            && !(self.cuda_frames || self.fast_scale || self.skip_loop_filter)
            && self.quality().0 != "ultrafast"
    }

    /// libx264's preset and constant rate factor, as `output` writes them.
    pub fn quality(&self) -> (String, f64) {
        let args = self.output(None);
        let after = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
        (after("-preset").unwrap_or_else(|| "veryfast".to_owned()), after("-crf").and_then(|c| c.parse().ok()).unwrap_or(23.0))
    }

    /// The card the encoder without restarts opens; None when all is made in memory, as for AMF, which finds its own.
    pub fn card(&self) -> Option<Value> {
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

    /// The settings of a card's encoder by name, as `output` gives them, without the rates, which change as it runs.
    pub fn settings(&self, bitrate: i64) -> BTreeMap<String, String> {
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

    /// Jellyfin's `GetNumberOfThreads`: the configured count, within the cores; 0 leaves it to ffmpeg.
    pub fn threads(&self) -> i64 {
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get() as i64);
        match self.options.encoding_thread_count {
            ..=0 => 0,
            count if count >= cores => cores,
            count => count,
        }
    }

    /// An encoder that ignores `-force_key_frames`: its key frames come only every GOP.
    pub fn gop_only(&self) -> bool {
        ["qsv", "nvenc", "amf", "rkmpp", "libsvtav1"].iter().any(|k| self.encoder.contains(k))
    }

    /// The encoder's own settings for key frames placed by `-force_key_frames` alone: no GOP, no scene cut, no open GOP.
    pub fn placed_keyframes(&self) -> Vec<String> {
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
    pub fn keyframes(&self, seconds: f64, fps: Option<f64>) -> Vec<String> {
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

    /// Jellyfin's `GetH26xOrAv1Encoder`, `GetHardwareVideoDecoder` and the tone mapping its filter chains choose;
    /// `software` after the hardware failed. `burn`: a subtitle is drawn, on frames in memory.
    pub fn choose(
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

    /// The arguments before `-i`: the devices of `GetInputVideoHwaccelArgs` and the decoder of `GetHwaccelType`.
    pub fn input(&self) -> Vec<String> {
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

    /// The chain after any drawn subtitle: no larger than `width`×`height`, tone mapped, in the encoder's format.
    // shortcut: VA-API and QSV tone map in software (not `tonemap_vaapi`), and decode and scale there too in the ffmpeg command;
    // AMF does all of it in software, as Jellyfin's Windows-only d3d11va chain is not ported.
    pub fn chain(&self, width: &str, height: &str, exact: bool) -> String {
        self.chain_on(width, height, exact, false)
    }

    /// The same for the encoder without restarts, which uploads what an encoder takes on its card: the frames leave this chain
    /// in planar 4:2:0, on which it draws a subtitle, or on the card they were decoded and scaled on.
    pub fn live_chain(&self, width: &str, height: &str) -> String {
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

    /// What ends the video chain, after any burnt subtitles: the upload to a VAAPI or QSV encoder's memory.
    pub fn upload(&self) -> &'static str {
        if self.encoder.ends_with("_vaapi") {
            ",hwupload"
        } else if self.encoder.ends_with("_qsv") {
            ",hwupload=extra_hw_frames=64"
        } else {
            ""
        }
    }

    /// `-c:v` and the settings of `GetEncoderParam`, then the rate of `GetVideoBitrateParam`.
    pub fn output(&self, bitrate: Option<i64>) -> Vec<String> {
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

#[cfg(test)]
mod tests {
    use super::{Caps, Options, Video};
    use crate::models::MediaStream;

    fn hdr() -> MediaStream {
        MediaStream {
            kind: "Video".into(),
            codec: Some("hevc".into()),
            bit_depth: Some(10),
            color_transfer: Some("smpte2084".into()),
            ..Default::default()
        }
    }

    fn options(kind: &str) -> Options {
        let tonemap = Options {
            tonemapping_algorithm: "bt2390".into(),
            tonemapping_range: "auto".into(),
            ..Default::default()
        };
        Options {
            hardware_acceleration_type: kind.into(),
            enable_hardware_encoding: true,
            vaapi_device: "/dev/dri/renderD128".into(),
            ..tonemap
        }
    }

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
