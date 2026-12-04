use super::*;
use crate::scan::naming::ExtraType;

// Ports of Jellyfin.Naming.Tests/Video/StackTests.cs and VideoListResolverTests.cs, rows in C# order.
// C# builds inputs with `VideoResolver.Resolve(i, is_dir, ...)` then `.OfType<VideoFileInfo>()`: `videos_of` does the same.

pub(super) fn videos_of(paths: &[&str], is_directory: bool) -> Vec<VideoFile> {
    paths
        .iter()
        .filter_map(|p| resolve(p, is_directory, true, ""))
        .collect()
}

pub(super) fn list(paths: &[&str]) -> Vec<Video> {
    resolve_videos(videos_of(paths, false), true, true, "", false)
}

fn assert_stack(stack: &FileStack, name: &str, count: usize) {
    assert_eq!(stack.name, name);
    assert_eq!(stack.files.len(), count);
}

#[test]
fn test_simple_stack() {
    let files = [
        "Bad Boys (2006) part1.mkv",
        "Bad Boys (2006) part2.mkv",
        "Bad Boys (2006) part3.mkv",
        "Bad Boys (2006) part4.mkv",
        "Bad Boys (2006)-trailer.mkv",
    ];
    let result = resolve_files(&files);
    assert_eq!(result.len(), 1);
    assert_stack(&result[0], "Bad Boys (2006)", 4);
}

#[test]
fn test_false_positives() {
    let rows: [&[&str]; 6] = [
        &["Bad Boys (2006).mkv", "Bad Boys (2007).mkv"],
        &["Bad Boys 2006.mkv", "Bad Boys 2007.mkv"],
        &["300 (2006).mkv", "300 (2007).mkv"],
        &["300 2006.mkv", "300 2007.mkv"],
        &[
            "Star Trek 1 - The motion picture.mkv",
            "Star Trek 2- The wrath of khan.mkv",
        ],
        &[
            "Red Riding in the Year of Our Lord 1983 (2009).mkv",
            "Red Riding in the Year of Our Lord 1980 (2009).mkv",
            "Red Riding in the Year of Our Lord 1974 (2009).mkv",
        ],
    ];
    for files in rows {
        assert!(resolve_files(files).is_empty(), "{files:?}");
    }
}

#[test]
fn test_stack_name() {
    let result = resolve_files(&["d:/movies/300 2006 part1.mkv", "d:/movies/300 2006 part2.mkv"]);
    assert_eq!(result.len(), 1);
    assert_stack(&result[0], "300 2006", 2);
}

#[test]
fn resolve_files_given_part_in_middle_of_name_returns_no_stack() {
    let files = [
        "Bad Boys (2006).part1.stv.unrated.multi.1080p.bluray.x264-rough.mkv",
        "Bad Boys (2006).part2.stv.unrated.multi.1080p.bluray.x264-rough.mkv",
        "Bad Boys (2006).part3.stv.unrated.multi.1080p.bluray.x264-rough.mkv",
        "Bad Boys (2006).part4.stv.unrated.multi.1080p.bluray.x264-rough.mkv",
        "Bad Boys (2006)-trailer.mkv",
    ];
    assert!(resolve_files(&files).is_empty());
}

#[test]
fn resolve_files_file_names_with_missing_part_type_returns_no_stack() {
    let files = [
        "Bad Boys (2006).mkv",
        "Bad Boys (2006) 1.mkv",
        "Bad Boys (2006) 2.mkv",
        "Bad Boys (2006) 3.mkv",
        "Bad Boys (2006)-trailer.mkv",
    ];
    assert!(resolve_files(&files).is_empty());
}

#[test]
fn test_simple_stack_with_numeric_name() {
    let files = [
        "300 (2006) part1.mkv",
        "300 (2006) part2.mkv",
        "300 (2006) part3.mkv",
        "300 (2006) part4.mkv",
        "300 (2006)-trailer.mkv",
    ];
    let result = resolve_files(&files);
    assert_eq!(result.len(), 1);
    assert_stack(&result[0], "300 (2006)", 4);
}

#[test]
fn test_mixed_expressions_not_allowed() {
    let files = [
        "Bad Boys (2006) part1.mkv",
        "Bad Boys (2006) part2.mkv",
        "Bad Boys (2006) part3.mkv",
        "Bad Boys (2006) parta.mkv",
        "Bad Boys (2006)-trailer.mkv",
    ];
    let result = resolve_files(&files);
    assert_eq!(result.len(), 1);
    assert_stack(&result[0], "Bad Boys (2006)", 3);
}

#[test]
fn test_dual_stacks() {
    let files = [
        "Bad Boys (2006) part1.mkv",
        "Bad Boys (2006) part2.mkv",
        "Bad Boys (2006) part3.mkv",
        "Bad Boys (2006) part4.mkv",
        "Bad Boys (2006)-trailer.mkv",
        "300 (2006) part1.mkv",
        "300 (2006) part2.mkv",
        "300 (2006) part3.mkv",
        "300 (2006)-trailer.mkv",
    ];
    let result = resolve_files(&files);
    assert_eq!(result.len(), 2);
    assert_stack(&result[1], "Bad Boys (2006)", 4);
    assert_stack(&result[0], "300 (2006)", 3);
}

#[test]
fn test_directories() {
    let result = resolve_directories(&["blah blah - cd 1", "blah blah - cd 2"]);
    assert_eq!(result.len(), 1);
    assert_stack(&result[0], "blah blah", 2);
}

#[test]
fn test_missing_parttype() {
    // All files are treated as separate movies: no stack.
    assert!(resolve_files(&["300a.mkv", "300b.mkv", "300c.mkv", "300-trailer.mkv"]).is_empty());
}

#[test]
fn test_fail_sequence() {
    let files = [
        "300 part1.mkv",
        "300 part2.mkv",
        "Avatar",
        "Avengers part1.mkv",
        "Avengers part2.mkv",
        "Avengers part3.mkv",
    ];
    let result = resolve_files(&files);
    assert_eq!(result.len(), 2);
    assert_stack(&result[0], "300", 2);
    assert_stack(&result[1], "Avengers", 3);
}

#[test]
fn test_mixed_expressions() {
    let files = [
        "Bad Boys (2006) part1.mkv",
        "Bad Boys (2006) part2.mkv",
        "Bad Boys (2006) part3.mkv",
        "Bad Boys (2006) part4.mkv",
        "Bad Boys (2006)-trailer.mkv",
        "300 (2006) parta.mkv",
        "300 (2006) partb.mkv",
        "300 (2006) partc.mkv",
        "300 (2006) partd.mkv",
        "300 (2006)-trailer.mkv",
        "300a.mkv",
        "300b.mkv",
        "300c.mkv",
        "300-trailer.mkv",
    ];
    // Only 'Bad Boys (2006)' and '300 (2006)' are stacks.
    let result = resolve_files(&files);
    assert_eq!(result.len(), 2);
    assert_stack(&result[0], "300 (2006)", 4);
    assert_stack(&result[1], "Bad Boys (2006)", 4);
}

#[test]
fn test_alpha_limit_of_four() {
    let files = [
        "300 (2006) parta.mkv",
        "300 (2006) partb.mkv",
        "300 (2006) partc.mkv",
        "300 (2006) partd.mkv",
        "300 (2006) parte.mkv",
        "300 (2006) partf.mkv",
        "300 (2006) partg.mkv",
        "300 (2006)-trailer.mkv",
    ];
    let result = resolve_files(&files);
    assert_eq!(result.len(), 1);
    assert_stack(&result[0], "300 (2006)", 4);
}

#[test]
fn test_mixed() {
    let entries = [
        ("Bad Boys (2006) part1.mkv", false),
        ("Bad Boys (2006) part2.mkv", false),
        ("300 (2006) part2", true),
        ("300 (2006) part3", true),
        ("300 (2006) part1", true),
    ];
    let result = resolve_stacks(&entries);
    assert_eq!(result.len(), 2);
    assert_stack(&result[0], "300 (2006)", 3);
    assert_stack(&result[1], "Bad Boys (2006)", 2);
}

#[test]
fn test_names_without_parts() {
    // No stacking here because there is no part/disc/etc.
    let files = [
        "Harry Potter and the Deathly Hallows.mkv",
        "Harry Potter and the Deathly Hallows 1.mkv",
        "Harry Potter and the Deathly Hallows 2.mkv",
        "Harry Potter and the Deathly Hallows 3.mkv",
        "Harry Potter and the Deathly Hallows 4.mkv",
    ];
    assert!(resolve_files(&files).is_empty());
}

#[test]
fn test_numbers_appearing_before_part_number() {
    let files = [
        "Neverland (2011)[720p][PG][Voted 6.5][Family-Fantasy]part1.mkv",
        "Neverland (2011)[720p][PG][Voted 6.5][Family-Fantasy]part2.mkv",
    ];
    let result = resolve_files(&files);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
}

#[test]
fn test_multi_discs() {
    let dirs = [
        "M:/Movies (DVD)/Movies (Musical)/The Sound of Music/The Sound of Music (1965) (Disc 01)",
        "M:/Movies (DVD)/Movies (Musical)/The Sound of Music/The Sound of Music (1965) (Disc 02)",
    ];
    let result = resolve_directories(&dirs);
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].files.len(), 2);
}

#[test]
fn directory_stack_contains_file() {
    let stack = FileStack::default();
    assert!(!stack.contains_file("XX", true));
}

#[test]
fn test_stack_and_extras() {
    let files = [
        "Harry Potter and the Deathly Hallows-trailer.mkv",
        "Harry Potter and the Deathly Hallows.trailer.mkv",
        "Harry Potter and the Deathly Hallows part1.mkv",
        "Harry Potter and the Deathly Hallows part2.mkv",
        "Harry Potter and the Deathly Hallows part3.mkv",
        "Harry Potter and the Deathly Hallows part4.mkv",
        "Batman-deleted.mkv",
        "Batman-sample.mkv",
        "Batman-trailer.mkv",
        "Batman part1.mkv",
        "Batman part2.mkv",
        "Batman part3.mkv",
        "Avengers.mkv",
        "Avengers-trailer.mkv",
        // Despite having a keyword in the name that will return an ExtraType, there's no original video to match it to.
        "trailer.mkv",
        // Same as above.
        "WillyWonka-trailer.mkv",
    ];
    let result = list(&files);
    assert_eq!(result.len(), 11);
    let batman = result.iter().find(|x| x.name == "Batman").expect("Batman");
    assert_eq!(batman.files.len(), 3);
    let harry = result
        .iter()
        .find(|x| x.name == "Harry Potter and the Deathly Hallows")
        .expect("Harry Potter");
    assert_eq!(harry.files.len(), 4);
    assert_eq!(result[2].extra_type, None);
    let expected = [
        ExtraType::Trailer,
        ExtraType::Trailer,
        ExtraType::DeletedScene,
        ExtraType::Sample,
        ExtraType::Trailer,
        ExtraType::Trailer,
        ExtraType::Trailer,
        ExtraType::Trailer,
    ];
    for (video, extra) in result[3..].iter().zip(expected) {
        assert_eq!(video.extra_type, Some(extra));
    }
}

#[test]
fn test_with_metadata() {
    // The .nfo is not a video: only 300.mkv is listed.
    assert_eq!(list(&["300.mkv", "300.nfo"]).len(), 1);
}

#[test]
fn test_with_extra() {
    let result = list(&["300.mkv", "300 - trailer.mkv"]);
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].extra_type, None);
    assert_eq!(result[1].extra_type, Some(ExtraType::Trailer));
}

#[test]
fn test_variation_with_folder_name() {
    let result = list(&[
        "X-Men Days of Future Past - 1080p.mkv",
        "X-Men Days of Future Past-trailer.mp4",
    ]);
    assert_eq!(result.len(), 2);
    assert_eq!(result[0].extra_type, None);
    assert_eq!(result[1].extra_type, Some(ExtraType::Trailer));
}

#[test]
fn test_trailer2() {
    let result = list(&[
        "X-Men Days of Future Past - 1080p.mkv",
        "X-Men Days of Future Past-trailer.mp4",
        "X-Men Days of Future Past-trailer2.mp4",
    ]);
    assert_eq!(result.len(), 3);
    assert_eq!(result[0].extra_type, None);
    assert_eq!(result[1].extra_type, Some(ExtraType::Trailer));
    assert_eq!(result[2].extra_type, Some(ExtraType::Trailer));
}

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
