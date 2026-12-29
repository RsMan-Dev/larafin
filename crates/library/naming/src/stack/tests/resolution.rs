use super::*;

#[test]
fn resolve_same_name_and_year_returns_single_item() {
    let result = list(&[
        "Looper (2012)-trailer.mkv",
        "Looper 2012-trailer.mkv",
        "Looper.2012.bluray.720p.x264.mkv",
    ]);
    assert_eq!(result.len(), 3);
    assert_eq!(result[0].extra_type, None);
    assert_eq!(result[1].extra_type, Some(ExtraType::Trailer));
    assert_eq!(result[2].extra_type, Some(ExtraType::Trailer));
}

#[test]
fn resolve_trailer_matches_folder_name_returns_single_item() {
    let result = list(&[
        "/movies/Looper (2012)/Looper (2012)-trailer.mkv",
        "/movies/Looper (2012)/Looper.bluray.720p.x264.mkv",
    ]);
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].extra_type, None);
    assert_eq!(result[1].extra_type, Some(ExtraType::Trailer));
}

#[test]
fn test_separate_files() {
    // These are separate, unrelated videos.
    let result = list(&[
        "My video 1.mkv",
        "My video 2.mkv",
        "My video 3.mkv",
        "My video 4.mkv",
        "My video 5.mkv",
    ]);
    assert_eq!(result.len(), 5);
}

#[test]
fn test_multi_disc() {
    let dirs = [
        "M:/Movies (DVD)/Movies (Musical)/Sound of Music (1965)/Sound of Music Disc 1",
        "M:/Movies (DVD)/Movies (Musical)/Sound of Music (1965)/Sound of Music Disc 2",
    ];
    let result = resolve_videos(videos_of(&dirs, true), true, true, "", false);
    assert_eq!(result.len(), 1);
}

#[test]
fn test_pound_sign() {
    // These are separate, unrelated videos (C# passes them as directories).
    let result = resolve_videos(
        videos_of(&["My movie #1.mp4", "My movie #2.mp4"], true),
        true,
        true,
        "",
        false,
    );
    assert_eq!(result.len(), 2);
}

#[test]
fn test_stacked_with_trailer() {
    let result = list(&[
        "No (2012) part1.mp4",
        "No (2012) part2.mp4",
        "No (2012) part1-trailer.mp4",
        "No (2012)-trailer.mp4",
    ]);
    assert_eq!(result.len(), 3);
    assert_eq!(result[0].extra_type, None);
    assert_eq!(result[1].extra_type, Some(ExtraType::Trailer));
    assert_eq!(result[2].extra_type, Some(ExtraType::Trailer));
}

#[test]
fn test_extras_by_folder_name() {
    let result = list(&[
        "/Movies/Top Gun (1984)/movie.mp4",
        "/Movies/Top Gun (1984)/Top Gun (1984)-trailer.mp4",
        "/Movies/Top Gun (1984)/Top Gun (1984)-trailer2.mp4",
        "/Movies/trailer.mp4",
    ]);
    assert_eq!(result.len(), 4);
    assert_eq!(result[0].extra_type, None);
    assert_eq!(result[1].extra_type, Some(ExtraType::Trailer));
    assert_eq!(result[2].extra_type, Some(ExtraType::Trailer));
    assert_eq!(result[3].extra_type, Some(ExtraType::Trailer));
}

#[test]
fn test_double_tags() {
    let files = [
        "/MCFAMILY-PC/Private3$/Heterosexual/Breast In Class 2 Counterfeit Racks (2011)/Breast In Class 2 Counterfeit Racks (2011) Disc 1 cd1.avi",
        "/MCFAMILY-PC/Private3$/Heterosexual/Breast In Class 2 Counterfeit Racks (2011)/Breast In Class 2 Counterfeit Racks (2011) Disc 1 cd2.avi",
        "/MCFAMILY-PC/Private3$/Heterosexual/Breast In Class 2 Counterfeit Racks (2011)/Breast In Class 2 Disc 2 cd1.avi",
        "/MCFAMILY-PC/Private3$/Heterosexual/Breast In Class 2 Counterfeit Racks (2011)/Breast In Class 2 Disc 2 cd2.avi",
    ];
    assert_eq!(list(&files).len(), 2);
}

#[test]
fn test_argument_out_of_range_exception() {
    assert_eq!(
        list(&["/nas-markrobbo78/Videos/INDEX HTPC/Movies/Watched/3 - ACTION/Argo (2012)/movie.mkv"]).len(),
        1
    );
}

#[test]
fn test_colony() {
    assert_eq!(list(&["The Colony.mkv"]).len(), 1);
}

#[test]
fn test_four_sisters() {
    // Not in a folder named 'Four Sisters and a Wedding': no version grouping.
    assert_eq!(
        list(&[
            "Four Sisters and a Wedding - A.avi",
            "Four Sisters and a Wedding - B.avi"
        ])
        .len(),
        2
    );
}

#[test]
fn test_four_rooms() {
    assert_eq!(list(&["Four Rooms - A.avi", "Four Rooms - A.mp4"]).len(), 2);
}

#[test]
fn test_movie_trailer() {
    let result = list(&[
        "/Server/Despicable Me/Despicable Me (2010).mkv",
        "/Server/Despicable Me/trailer.mkv",
    ]);
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].extra_type, None);
    assert_eq!(result[1].extra_type, Some(ExtraType::Trailer));
}

#[test]
fn resolve_trailer_in_trailers_folder_returns_correct_extra_type() {
    let result = list(&[
        "/Server/Despicable Me/Despicable Me (2010).mkv",
        "/Server/Despicable Me/trailers/some title.mkv",
    ]);
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].extra_type, None);
    assert_eq!(result[1].extra_type, Some(ExtraType::Trailer));
}

#[test]
fn test_subfolders() {
    let result = list(&[
        "/Movies/Despicable Me/Despicable Me.mkv",
        "/Movies/Despicable Me/trailers/trailer.mkv",
    ]);
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].extra_type, None);
    assert_eq!(result[1].extra_type, Some(ExtraType::Trailer));
}

#[test]
fn contains_file_rejects_empty_name() {
    let stack = FileStack { name: "Movie".to_owned(), files: vec!["/Movies/Movie part1.mkv".to_owned()], is_directory: false };
    assert!(!stack.contains_file("", false));
}

#[test]
fn resolve_files_of_no_files_returns_no_stack() {
    assert!(resolve_files(&[]).is_empty());
}

#[test]
fn resolve_directories_of_single_folder_returns_no_stack() {
    assert!(resolve_directories(&["/Movies/Movie part1"]).is_empty());
}

#[test]
fn resolve_stacks_ignores_entries_that_are_not_videos() {
    assert!(resolve_stacks(&[("/Movies/Movie part1.txt", false), ("/Movies/Movie part2.txt", false)]).is_empty());
}
