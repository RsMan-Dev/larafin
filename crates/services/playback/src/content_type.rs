//! The content type each container is served as.

/// The content type of a container, or of the segments (`ts`) and transcodes (`mp3`, `aac`, `opus`).
pub fn mime(container: &str) -> &'static str {
    match container {
        "mp3" => "audio/mpeg",
        "aac" => "audio/aac",
        "flac" => "audio/flac",
        "wav" => "audio/wav",
        "ogg" | "opus" => "audio/ogg",
        "m4a" | "mp4" => "audio/mp4",
        "ts" => "video/mp2t",
        _ => "application/octet-stream",
    }
}
