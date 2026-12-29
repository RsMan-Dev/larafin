use super::*;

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
