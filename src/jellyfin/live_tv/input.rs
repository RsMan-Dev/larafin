//! How ffmpeg reads a tuner stream, from the tuner's Jellyfin options (`EncodingHelper.GetInputModifier`, `EncodedRecorder`).

use crate::models::TunerHost;

/// Jellyfin's user agent for an HTTP stream when the tuner sets none.
const BROWSER: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/122.0.0.0 Safari/537.36";

/// The ffmpeg arguments that go before `-i`.
pub fn args(host: &TunerHost, url: &str) -> Vec<String> {
    let mut flags = String::from("+genpts");
    if host.ignore_dts {
        flags.push_str("+igndts");
    }
    let mut args = vec!["-fflags".to_owned(), flags];
    if url.starts_with("http://") || url.starts_with("https://") {
        args.extend(["-user_agent".to_owned(), host.user_agent.clone().filter(|a| !a.trim().is_empty()).unwrap_or_else(|| BROWSER.to_owned())]);
    }
    // Jellyfin leaves RTSP at its own pace.
    if host.read_at_native_framerate && !url.starts_with("rtsp://") {
        args.push("-re".to_owned());
    }
    if host.enable_stream_looping {
        args.extend("-stream_loop -1 -reconnect_at_eof 1 -reconnect_streamed 1 -reconnect_delay_max 2".split(' ').map(str::to_owned));
    }
    args
}

/// The output bitrate ceiling, Jellyfin's `FallbackMaxStreamingBitrate`: `-maxrate` and a buffer of two seconds.
pub fn bitrate_cap(host: &TunerHost) -> Vec<String> {
    let rate = host.fallback_max_streaming_bitrate;
    if rate <= 0 {
        return Vec::new();
    }
    ["-maxrate".to_owned(), rate.to_string(), "-bufsize".to_owned(), (i64::from(rate) * 2).to_string()].into()
}
