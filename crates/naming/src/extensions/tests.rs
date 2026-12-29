use super::*;

#[test]
fn is_audio_file_accepts_flac() {
    assert!(is_audio_file("/Music/Album/track.flac"));
}

#[test]
fn is_audio_file_rejects_video_file() {
    assert!(!is_audio_file("/Movies/Movie.mkv"));
}

#[test]
fn has_extension_ignores_case() {
    assert!(has_extension("/Music/track.FLAC", AUDIO_FILE_EXTENSIONS));
}
