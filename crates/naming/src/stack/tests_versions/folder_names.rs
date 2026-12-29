use super::*;

#[test]
fn resolve_given_folder_name_with_brackets_and_hyphens_groups_based_on_folder_name() {
    let result = list(&[
        "/movies/John Wick - Kapitel 3 (2019) [imdbid=tt6146586]/John Wick - Kapitel 3 (2019) [imdbid=tt6146586] - Version 1.mkv",
        "/movies/John Wick - Kapitel 3 (2019) [imdbid=tt6146586]/John Wick - Kapitel 3 (2019) [imdbid=tt6146586] - Version 2.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].alternate_versions.len(), 1);
}

#[test]
fn resolve_given_unclosed_brackets_does_not_group() {
    let result = list(&[
        "/movies/John Wick - Chapter 3 (2019)/John Wick - Chapter 3 (2019) [Version 1].mkv",
        "/movies/John Wick - Chapter 3 (2019)/John Wick - Chapter 3 (2019) [Version 2.mkv",
    ]);
    assert_eq!(result.len(), 2);
}

#[test]
fn test_empty_list() {
    assert!(resolve_videos(Vec::new(), true, true, "", false).is_empty());
}

#[test]
fn resolve_given_underscore_separator_groups_versions() {
    let result = list(&[
        "/movies/Movie (2020)/Movie (2020)_4K.mkv",
        "/movies/Movie (2020)/Movie (2020)_1080p.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].alternate_versions.len(), 1);
}

#[test]
fn resolve_given_dot_separator_groups_versions() {
    let result = list(&[
        "/movies/Movie (2020)/Movie (2020).UHD.mkv",
        "/movies/Movie (2020)/Movie (2020).1080p.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].alternate_versions.len(), 1);
}
