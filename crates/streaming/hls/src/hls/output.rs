/// What a Jellyfin HLS URL asks for, by Jellyfin's names; a missing `Allow*StreamCopy` allows the copy.
#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[derive(Clone, Default)]
pub struct Output {
    pub audio_stream_index: Option<i64>,
    pub subtitle_stream_index: Option<i64>,
    pub subtitle_method: Option<String>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
    pub allow_video_stream_copy: Option<bool>,
    pub allow_audio_stream_copy: Option<bool>,
    pub audio_channels: Option<i64>,
    pub max_audio_channels: Option<i64>,
    pub transcoding_max_audio_channels: Option<i64>,
    pub max_width: Option<i64>,
    pub max_height: Option<i64>,
    pub video_bit_rate: Option<i64>,
    pub audio_bit_rate: Option<i64>,
    pub audio_sample_rate: Option<i64>,
    pub segment_container: Option<String>,
    pub segment_length: Option<u32>,
    pub max_framerate: Option<f64>,
    pub framerate: Option<f64>,
    pub enable_subtitles_in_manifest: Option<bool>,
    pub enable_adaptive_bitrate_streaming: Option<bool>,
    /// The ranges the client shows per codec ("SDR,HDR10,HLG"), as Jellyfin's clients name them; none sent allows every range.
    #[serde(rename = "hevc-rangetype")]
    pub hevc_range_type: Option<String>,
    #[serde(rename = "av1-rangetype")]
    pub av1_range_type: Option<String>,
    #[serde(rename = "vp9-rangetype")]
    pub vp9_range_type: Option<String>,
    /// The codec limits a device profile set (`h264-profile=high,main`, `hevc-level=153`): a source above them is encoded.
    #[serde(rename = "h264-profile")]
    pub h264_profile: Option<String>,
    #[serde(rename = "hevc-profile")]
    pub hevc_profile: Option<String>,
    #[serde(rename = "av1-profile")]
    pub av1_profile: Option<String>,
    #[serde(rename = "h264-level")]
    pub h264_level: Option<String>,
    #[serde(rename = "hevc-level")]
    pub hevc_level: Option<String>,
    #[serde(rename = "av1-level")]
    pub av1_level: Option<String>,
    #[serde(rename = "h264-videobitdepth")]
    pub h264_video_bit_depth: Option<String>,
    #[serde(rename = "hevc-videobitdepth")]
    pub hevc_video_bit_depth: Option<String>,
    #[serde(rename = "av1-videobitdepth")]
    pub av1_video_bit_depth: Option<String>,
    /// `{codec}-deinterlace=true`: the client shows no interlaced frames, such a source is encoded.
    #[serde(rename = "h264-deinterlace")]
    pub h264_deinterlace: Option<String>,
    #[serde(rename = "hevc-deinterlace")]
    pub hevc_deinterlace: Option<String>,
    pub de_interlace: Option<bool>,
    /// The size asked for: the output keeps the source's aspect from the one side given, as Jellyfin's `DrawingUtils.Resize`.
    pub width: Option<i64>,
    pub height: Option<i64>,
    /// A source deeper than this is encoded, not copied.
    pub max_video_bit_depth: Option<i64>,
    #[serde(rename = "enableMpegtsM2TsMode")]
    pub enable_mpegts_m2ts_mode: Option<bool>,
    /// The video stream asked for, by its index in the file; the first video stream when none is.
    pub video_stream_index: Option<i64>,
    /// Jellyfin refuses a dynamic segment that starts past zero; the playlist ignores it.
    pub start_time_ticks: Option<i64>,
    /// Jellyfin's RequireAvc, RequireNonAnamorphic and MaxRefFrames: a source failing one is encoded, not copied.
    pub require_avc: Option<bool>,
    pub require_non_anamorphic: Option<bool>,
    pub max_ref_frames: Option<i64>,
    /// Segments a live playlist waits for before it is answered.
    pub min_segments: Option<i64>,
    /// The play session the URL names: its transcoded runs are kept and stopped by it.
    pub play_session_id: Option<String>,
    /// The device of the request's session, the other owner a run is stopped by.
    pub device_id: Option<String>,
    /// The max the device asked for itself, total bit/s (PlaybackInfo's `ClientMaxBitrate`, carried in every URL of the
    /// stream, so that a restart keeps it). Absent or not positive: no max is known. Read under the exact name the URL has:
    /// `larafin_casing::rewrite` only knows Jellyfin's own names, and left this one unread in camelCase.
    #[serde(rename = "ClientMaxBitrate")]
    pub client_max_bitrate: Option<i64>,
    /// The user may not transcode video: copied when the source has one, whatever the client asked.
    #[serde(skip)]
    pub force_copy: bool,
}
