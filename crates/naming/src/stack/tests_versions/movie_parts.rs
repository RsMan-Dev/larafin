use super::*;

#[test]
fn test_movie_stacking_with_part_naming() {
    let result = list(&["/movies/Movie/Movie part1.mkv", "/movies/Movie/Movie part2.mkv"]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
}

#[test]
fn test_movie_stacking_with_dash_part_naming() {
    let result = list(&["/movies/Movie/Movie - part1.mkv", "/movies/Movie/Movie - part2.mkv"]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
}

#[test]
fn test_movie_stacking_with_pt_naming() {
    let result = list(&["/movies/Movie/Movie.pt1.mkv", "/movies/Movie/Movie.pt2.mkv"]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
}

#[test]
fn test_movie_stacking_with_hyphen_no_spaces() {
    let result = list(&["/movies/Movie/Movie-part1.mkv", "/movies/Movie/Movie-part2.mkv"]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
}

#[test]
fn test_movie_stacking_with_hyphen_no_spaces_and_version() {
    let result = list(&[
        "/movies/Movie/Movie-1080p-part1.mkv",
        "/movies/Movie/Movie-1080p-part2.mkv",
        "/movies/Movie/Movie-720p.mkv",
    ]);
    assert_eq!(result.len(), 1);
    // The stacked 1080p (2 files) is primary, 720p is alternate.
    assert_eq!(result[0].files.len(), 2);
    assert_eq!(result[0].alternate_versions.len(), 1);
}

#[test]
fn test_movie_multi_version_with_stacked_alternate() {
    // The folder-named file is primary, and an alternate version is itself a stack: it keeps all its files.
    let result = list(&[
        "/movies/Inception (2010)/Inception (2010).mkv",
        "/movies/Inception (2010)/Inception (2010) - 4k part1.mkv",
        "/movies/Inception (2010)/Inception (2010) - 4k part2.mkv",
    ]);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 1);
    assert_eq!(main_path(&result[0]), "/movies/Inception (2010)/Inception (2010).mkv");
    assert_eq!(result[0].alternate_versions.len(), 1);
    let stacked = &result[0].alternate_versions[0];
    assert_eq!(stacked.files.len(), 2);
    assert!(stacked.files.iter().all(|f| f.path.contains("4k part")));
}
