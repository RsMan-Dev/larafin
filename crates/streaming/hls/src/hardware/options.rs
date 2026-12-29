use serde::Deserialize;

/// The fields of Jellyfin's `EncodingOptions` that shape an encoding.
#[derive(Debug, Clone, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase", default)]
pub(crate) struct Options {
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

pub(crate) fn all_threads() -> i64 {
    -1
}

pub(crate) fn throttle_delay() -> i64 {
    180
}

/// The `encoding` section as stored over Jellyfin's defaults; one the fields do not fit encodes in software.
pub(crate) async fn options() -> laravel::Result<Options> {
    let mut section = laravel::resolve::<larafin_preferences::Preferences>().await?.section("encoding").await?;
    // A stored null is no setting: the field keeps its default instead of failing the whole section.
    if let Some(fields) = section.as_object_mut() {
        fields.retain(|_, v| !v.is_null());
    }
    Ok(serde_json::from_value(section).unwrap_or_else(|error| {
        tracing::warn!(%error, "encoding settings unreadable, software defaults used");
        Options::default()
    }))
}
