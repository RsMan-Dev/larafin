use super::*;

#[test]
fn resolve_valid_file_name() {
    let rows = [
        file("/server/Movies/7 Psychos.mkv/7 Psychos.mkv", Some("mkv"), "7 Psychos"),
        VideoFile {
            year: Some(2005),
            ..file(
                "/server/Movies/3 days to kill (2005)/3 days to kill (2005).mkv",
                Some("mkv"),
                "3 days to kill",
            )
        },
        file(
            "/server/Movies/American Psycho/American.Psycho.mkv",
            Some("mkv"),
            "American.Psycho",
        ),
        VideoFile {
            year: Some(2006),
            is_3d: true,
            format_3d: Some("sbs".into()),
            ..file(
                "/server/Movies/brave (2007)/brave (2006).3d.sbs.mkv",
                Some("mkv"),
                "brave",
            )
        },
        VideoFile {
            year: Some(2006),
            ..file("/server/Movies/300 (2007)/300 (2006).3d1.sbas.mkv", Some("mkv"), "300")
        },
        VideoFile {
            year: Some(2006),
            is_3d: true,
            format_3d: Some("sbs".into()),
            ..file("/server/Movies/300 (2007)/300 (2006).3d.sbs.mkv", Some("mkv"), "300")
        },
        VideoFile {
            year: Some(2006),
            is_stub: true,
            stub_type: Some("bluray".into()),
            ..file(
                "/server/Movies/brave (2007)/brave (2006)-trailer.bluray.disc",
                Some("disc"),
                "brave",
            )
        },
        VideoFile {
            year: Some(2006),
            is_stub: true,
            stub_type: Some("bluray".into()),
            ..file(
                "/server/Movies/300 (2007)/300 (2006)-trailer.bluray.disc",
                Some("disc"),
                "300",
            )
        },
        VideoFile {
            year: Some(2006),
            is_stub: true,
            stub_type: Some("bluray".into()),
            ..file(
                "/server/Movies/Brave (2007)/Brave (2006).bluray.disc",
                Some("disc"),
                "Brave",
            )
        },
        VideoFile {
            year: Some(2006),
            is_stub: true,
            stub_type: Some("bluray".into()),
            ..file("/server/Movies/300 (2007)/300 (2006).bluray.disc", Some("disc"), "300")
        },
        VideoFile {
            year: Some(2006),
            extra_type: Some(ExtraType::Trailer),
            ..file("/server/Movies/300 (2007)/300 (2006)-trailer.mkv", Some("mkv"), "300")
        },
        VideoFile {
            year: Some(2006),
            extra_type: Some(ExtraType::Trailer),
            ..file(
                "/server/Movies/Brave (2007)/Brave (2006)-trailer.mkv",
                Some("mkv"),
                "Brave",
            )
        },
        VideoFile {
            year: Some(2006),
            ..file("/server/Movies/300 (2007)/300 (2006).mkv", Some("mkv"), "300")
        },
        VideoFile {
            year: Some(1995),
            ..file(
                "/server/Movies/Bad Boys (1995)/Bad Boys (1995).mkv",
                Some("mkv"),
                "Bad Boys",
            )
        },
        VideoFile {
            year: Some(2006),
            ..file("/server/Movies/Brave (2007)/Brave (2006).mkv", Some("mkv"), "Brave")
        },
        VideoFile {
            year: Some(1988),
            ..file(
                "/server/Movies/Rain Man 1988 REMASTERED 1080p BluRay x264 AAC - JEFF/Rain Man 1988 REMASTERED 1080p BluRay x264 AAC - JEFF.mp4",
                Some("mp4"),
                "Rain Man",
            )
        },
    ];
    for expected in rows {
        let result = resolve(&expected.path, false, true, "").expect(&expected.path);

        assert_eq!(result.path, expected.path);
        assert_eq!(result.container, expected.container, "{}", expected.path);
        assert_eq!(result.name, expected.name, "{}", expected.path);
        assert_eq!(result.year, expected.year, "{}", expected.path);
        assert_eq!(result.extra_type, expected.extra_type, "{}", expected.path);
        assert_eq!(result.format_3d, expected.format_3d, "{}", expected.path);
        assert_eq!(result.is_3d, expected.is_3d, "{}", expected.path);
        assert_eq!(result.is_stub, expected.is_stub, "{}", expected.path);
        assert_eq!(result.stub_type, expected.stub_type, "{}", expected.path);
        assert_eq!(result.is_directory, expected.is_directory, "{}", expected.path);
        assert_eq!(
            result.file_name_without_extension(),
            expected.file_name_without_extension(),
            "{}",
            expected.path
        );
    }
}

#[test]
fn resolve_file_empty_path() {
    assert_eq!(resolve("", false, true, ""), None);
}

#[test]
fn resolve_directory() {
    let paths = ["/Server/Iron Man", "Batman", ""];
    let results: Vec<Option<VideoFile>> = paths.iter().map(|path| resolve(path, true, true, "")).collect();

    assert_eq!(results.len(), 3);
    assert!(results[0].is_some());
    assert!(results[1].is_some());
    assert!(results[2].is_none());
    for result in results.iter().flatten() {
        assert_eq!(result.container, None);
    }
}

#[test]
fn naming_options_compile() {
    // Forces the tables: a bad pattern panics here.
    assert!(!CLEAN_DATE_TIMES.is_empty());
    assert!(!CLEAN_STRINGS.is_empty());
}

#[test]
fn resolve_returns_none_for_non_video_file() {
    assert_eq!(resolve("/Movies/notes.txt", false, true, ""), None);
}
