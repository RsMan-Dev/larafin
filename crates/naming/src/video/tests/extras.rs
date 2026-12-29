use super::*;

#[test]
fn test_kodi_extras() {
    assert_eq!(extra("trailer.mp4", ""), Some(ExtraType::Trailer));
    assert_eq!(extra("300-trailer.mp4", ""), Some(ExtraType::Trailer));
    assert_eq!(extra("300.trailer.mp4", ""), Some(ExtraType::Trailer));
    assert_eq!(extra("300_trailer.mp4", ""), Some(ExtraType::Trailer));
    assert_eq!(extra("300 - trailer.mp4", ""), Some(ExtraType::Trailer));

    assert_eq!(extra("theme.mp3", ""), Some(ExtraType::ThemeSong));
}

#[test]
fn test_expanded_extras() {
    assert_eq!(extra("trailer.mp4", ""), Some(ExtraType::Trailer));
    assert_eq!(extra("trailer2.mp4", ""), Some(ExtraType::Trailer));
    assert_eq!(extra("trailer.mp3", ""), None);
    assert_eq!(extra("300-trailer.mp4", ""), Some(ExtraType::Trailer));
    assert_eq!(extra("stuff trailerthings.mkv", ""), None);

    assert_eq!(extra("theme.mp3", ""), Some(ExtraType::ThemeSong));
    assert_eq!(extra("theme.mkv", ""), None);

    assert_eq!(extra("300-scene.mp4", ""), Some(ExtraType::Scene));
    assert_eq!(extra("300-scene2.mp4", ""), Some(ExtraType::Scene));
    assert_eq!(extra("300-clip.mp4", ""), Some(ExtraType::Clip));

    assert_eq!(extra("300-deleted.mp4", ""), Some(ExtraType::DeletedScene));
    assert_eq!(extra("300-deletedscene.mp4", ""), Some(ExtraType::DeletedScene));
    assert_eq!(extra("300-interview.mp4", ""), Some(ExtraType::Interview));
    assert_eq!(extra("300-behindthescenes.mp4", ""), Some(ExtraType::BehindTheScenes));
    assert_eq!(extra("300-featurette.mp4", ""), Some(ExtraType::Featurette));
    assert_eq!(extra("300-short.mp4", ""), Some(ExtraType::Short));
    assert_eq!(extra("300-extra.mp4", ""), Some(ExtraType::Unknown));
    assert_eq!(extra("300-other.mp4", ""), Some(ExtraType::Unknown));
}

#[test]
fn test_directories_audio_extras() {
    let rows = [("theme-music", ExtraType::ThemeSong)];
    for (dir, kind) in rows {
        assert_eq!(extra(&format!("{dir}/300.mp3"), ""), Some(kind));
        assert_eq!(extra(&format!("300/{dir}/something.mp3"), ""), Some(kind));
        assert_eq!(
            extra(&format!("/data/something/Movies/300/{dir}/whoknows.mp3"), ""),
            Some(kind)
        );
    }
}

#[test]
fn test_directories_video_extras() {
    let rows = [
        ("behind the scenes", ExtraType::BehindTheScenes),
        ("deleted scenes", ExtraType::DeletedScene),
        ("interviews", ExtraType::Interview),
        ("scenes", ExtraType::Scene),
        ("samples", ExtraType::Sample),
        ("shorts", ExtraType::Short),
        ("trailers", ExtraType::Trailer),
        ("featurettes", ExtraType::Featurette),
        ("clips", ExtraType::Clip),
        ("backdrops", ExtraType::ThemeVideo),
        ("extra", ExtraType::Unknown),
        ("extras", ExtraType::Unknown),
        ("other", ExtraType::Unknown),
    ];
    for (dir, kind) in rows {
        assert_eq!(extra(&format!("{dir}/300.mp4"), ""), Some(kind));
        assert_eq!(extra(&format!("300/{dir}/something.mkv"), ""), Some(kind));
        assert_eq!(
            extra(&format!("/data/something/Movies/300/{dir}/whoknows.mp4"), ""),
            Some(kind)
        );
    }
}

#[test]
fn test_non_extra_directories() {
    for dir in ["gibberish", "not a scene", "The Big Short"] {
        assert_eq!(extra(&format!("{dir}/300.mp4"), ""), None);
        assert_eq!(extra(&format!("300/{dir}/something.mkv"), ""), None);
        assert_eq!(
            extra(&format!("/data/something/Movies/300/{dir}/whoknows.mp4"), ""),
            None
        );
        assert_eq!(extra(&format!("/data/something/Movies/{dir}/{dir}.mp4"), ""), None);
    }
}

#[test]
fn test_top_level_directories_with_audio_extra_names() {
    let dir = "theme-music";
    let root = format!("/data/something/{dir}");
    assert_eq!(extra(&format!("{root}/300.mp3"), &root), None);
    assert_eq!(
        extra(&format!("{root}/300/{dir}/something.mp3"), &root),
        Some(ExtraType::ThemeSong)
    );
}

#[test]
fn test_top_level_directories_with_video_extra_names() {
    let rows = [
        ("trailers", ExtraType::Trailer),
        ("backdrops", ExtraType::ThemeVideo),
        ("behind the scenes", ExtraType::BehindTheScenes),
        ("deleted scenes", ExtraType::DeletedScene),
        ("interviews", ExtraType::Interview),
        ("scenes", ExtraType::Scene),
        ("samples", ExtraType::Sample),
        ("shorts", ExtraType::Short),
        ("featurettes", ExtraType::Featurette),
        ("extras", ExtraType::Unknown),
        ("extra", ExtraType::Unknown),
        ("other", ExtraType::Unknown),
        ("clips", ExtraType::Clip),
    ];
    for (dir, kind) in rows {
        let root = format!("/data/something/{dir}");
        assert_eq!(extra(&format!("{root}/300.mp4"), &root), None);
        assert_eq!(extra(&format!("{root}/300/{dir}/something.mkv"), &root), Some(kind));
    }
}

#[test]
fn test_sample() {
    assert_eq!(extra("sample.mp4", ""), Some(ExtraType::Sample));
    assert_eq!(extra("300-sample.mp4", ""), Some(ExtraType::Sample));
    assert_eq!(extra("300.sample.mp4", ""), Some(ExtraType::Sample));
    assert_eq!(extra("300_sample.mp4", ""), Some(ExtraType::Sample));
    assert_eq!(extra("300 - sample.mp4", ""), Some(ExtraType::Sample));
    assert_eq!(extra("sample1.mp4", ""), Some(ExtraType::Sample));
    assert_eq!(extra("Sample2.mkv", ""), Some(ExtraType::Sample));
}

#[test]
fn test_suffix_part_of_title() {
    assert_eq!(extra("I Live In A Trailer.mp4", ""), None);
    assert_eq!(extra("The DNA Sample.mp4", ""), None);
}

#[test]
fn extra_info_of_plain_file_is_none() {
    assert_eq!(extra_info("/Movies/Movie (2010).mkv", "/Movies"), None);
}
