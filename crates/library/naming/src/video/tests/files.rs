use super::*;

#[test]
fn is_video_file_accepts_matroska() {
    assert!(is_video_file("/Movies/Movie.mkv"));
}

#[test]
fn is_video_file_rejects_text_file() {
    assert!(!is_video_file("/Movies/notes.txt"));
}

#[test]
fn is_video_file_rejects_name_without_extension() {
    assert!(!is_video_file("/Movies/Movie"));
}

#[test]
fn is_stub_file_accepts_disc_extension() {
    assert!(is_stub_file("/Movies/Movie.dvd.disc"));
}

#[test]
fn is_stub_file_rejects_video_file() {
    assert!(!is_stub_file("/Movies/Movie.mkv"));
}

#[test]
fn file_name_without_extension_drops_the_extension() {
    let file = VideoFile { path: "/Movies/Movie.mkv".to_owned(), ..Default::default() };
    assert_eq!(file.file_name_without_extension(), "Movie");
}

#[test]
fn file_name_without_extension_of_directory_keeps_its_whole_name() {
    let file = VideoFile { path: "/Movies/Movie.2010".to_owned(), is_directory: true, ..Default::default() };
    assert_eq!(file.file_name_without_extension(), "Movie.2010");
}

#[test]
fn file_name_without_extension_of_empty_path_is_empty() {
    assert_eq!(VideoFile::default().file_name_without_extension(), "");
}
