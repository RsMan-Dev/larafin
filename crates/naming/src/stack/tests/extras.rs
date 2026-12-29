use super::*;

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
