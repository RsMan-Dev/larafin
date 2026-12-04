use std::path::Path;

use super::*;
use crate::scan::naming::{CLEAN_DATE_TIMES, CLEAN_STRINGS, ExtraType};

// Ports of Jellyfin.Naming.Tests/Video/*.cs and Common/NamingOptionsTest.cs. Rows keep the C# order.

fn file(path: &str, container: Option<&str>, name: &str) -> VideoFile {
    VideoFile {
        path: path.to_owned(),
        container: container.map(str::to_owned),
        name: name.to_owned(),
        ..Default::default()
    }
}

fn extra(path: &str, library_root: &str) -> Option<ExtraType> {
    extra_info(path, library_root).map(|(t, _)| t)
}

#[test]
fn clean_string_needs_cleaning() {
    let rows = [
        ("Super movie 480p.mp4", "Super movie"),
        ("Super movie Multi.mp4", "Super movie"),
        ("Super movie 480p 2001.mp4", "Super movie"),
        ("Super movie [480p].mp4", "Super movie"),
        ("480 Super movie [tmdbid=12345].mp4", "480 Super movie"),
        ("Crouching.Tiger.Hidden.Dragon.4k.mkv", "Crouching.Tiger.Hidden.Dragon"),
        (
            "Crouching.Tiger.Hidden.Dragon.UltraHD.mkv",
            "Crouching.Tiger.Hidden.Dragon",
        ),
        ("Crouching.Tiger.Hidden.Dragon.UHD.mkv", "Crouching.Tiger.Hidden.Dragon"),
        ("Crouching.Tiger.Hidden.Dragon.HDR.mkv", "Crouching.Tiger.Hidden.Dragon"),
        ("Crouching.Tiger.Hidden.Dragon.HDC.mkv", "Crouching.Tiger.Hidden.Dragon"),
        ("Crouching.Tiger.Hidden.Dragon-HDC.mkv", "Crouching.Tiger.Hidden.Dragon"),
        (
            "Crouching.Tiger.Hidden.Dragon.BDrip.mkv",
            "Crouching.Tiger.Hidden.Dragon",
        ),
        (
            "Crouching.Tiger.Hidden.Dragon.BDrip-HDC.mkv",
            "Crouching.Tiger.Hidden.Dragon",
        ),
        (
            "Crouching.Tiger.Hidden.Dragon.4K.UltraHD.HDR.BDrip-HDC.mkv",
            "Crouching.Tiger.Hidden.Dragon",
        ),
        ("Last.Call.for.Nowhere.WEB-DL.1080p", "Last.Call.for.Nowhere"),
        ("[HorribleSubs] Made in Abyss - 13 [720p].mkv", "Made in Abyss"),
        (
            "[Tsundere] Kore wa Zombie Desu ka of the Dead [BDRip h264 1920x1080 FLAC]",
            "Kore wa Zombie Desu ka of the Dead",
        ),
        (
            "[Erai-raws] Jujutsu Kaisen - 03 [720p][Multiple Subtitle].mkv",
            "Jujutsu Kaisen",
        ),
        ("[OCN] 애타는 로맨스 720p-NEXT", "애타는 로맨스"),
        ("[tvN] 혼술남녀.E01-E16.720p-NEXT", "혼술남녀"),
        ("[tvN] 연애말고 결혼 E01~E16 END HDTV.H264.720p-WITH", "연애말고 결혼"),
        (
            "2026年01月10日23時00分00秒-[新]TRIGUN　STARGAZE[字].mp4",
            "2026年01月10日23時00分00秒-[新]TRIGUN　STARGAZE",
        ),
        // skipped: FIXME in the C# test, "After The Sunset - [0004].mkv" is not cleaned yet
    ];
    for (input, expected) in rows {
        assert_eq!(clean_string(input).as_deref(), Some(expected), "{input}");
    }
}

#[test]
fn clean_string_doesnt_need_cleaning() {
    // The C# null row is ported as "", which takes the same empty-name path.
    let rows = [
        "",
        "Super movie(2009).mp4",
        "[rec].mkv",
        "American.Psycho.mkv",
        "American Psycho.mkv",
        "Run lola run (lola rennt) (2009).mp4",
        "2026年01月05日00時55分00秒-[新]違国日記【ＡＮｉＭｉＤＮｉＧＨＴ！！！】＃１.mp4",
    ];
    for input in rows {
        assert_eq!(clean_string(input), None, "{input}");
    }
}

#[test]
fn clean_date_time_test() {
    let rows = [
        (
            "The Wolf of Wall Street (2013).mkv",
            "The Wolf of Wall Street",
            Some(2013),
        ),
        (
            "The Wolf of Wall Street 2 (2013).mkv",
            "The Wolf of Wall Street 2",
            Some(2013),
        ),
        (
            "The Wolf of Wall Street - 2 (2013).mkv",
            "The Wolf of Wall Street - 2",
            Some(2013),
        ),
        (
            "The Wolf of Wall Street 2001 (2013).mkv",
            "The Wolf of Wall Street 2001",
            Some(2013),
        ),
        ("300 (2006).mkv", "300", Some(2006)),
        ("d:/movies/300 (2006).mkv", "300", Some(2006)),
        ("300 2 (2006).mkv", "300 2", Some(2006)),
        ("300 - 2 (2006).mkv", "300 - 2", Some(2006)),
        ("300 2001 (2006).mkv", "300 2001", Some(2006)),
        (
            "curse.of.chucky.2013.stv.unrated.multi.1080p.bluray.x264-rough",
            "curse.of.chucky",
            Some(2013),
        ),
        (
            "curse.of.chucky.2013.stv.unrated.multi.2160p.bluray.x264-rough",
            "curse.of.chucky",
            Some(2013),
        ),
        ("/server/Movies/300 (2007)/300 (2006).bluray.disc", "300", Some(2006)),
        ("Arrival.2016.2160p.Blu-Ray.HEVC.mkv", "Arrival", Some(2016)),
        ("The Wolf of Wall Street (2013)", "The Wolf of Wall Street", Some(2013)),
        (
            "The Wolf of Wall Street 2 (2013)",
            "The Wolf of Wall Street 2",
            Some(2013),
        ),
        (
            "The Wolf of Wall Street - 2 (2013)",
            "The Wolf of Wall Street - 2",
            Some(2013),
        ),
        (
            "The Wolf of Wall Street 2001 (2013)",
            "The Wolf of Wall Street 2001",
            Some(2013),
        ),
        ("300 (2006)", "300", Some(2006)),
        ("d:/movies/300 (2006)", "300", Some(2006)),
        ("300 2 (2006)", "300 2", Some(2006)),
        ("300 - 2 (2006)", "300 - 2", Some(2006)),
        ("300 2001 (2006)", "300 2001", Some(2006)),
        ("/server/Movies/300 (2007)/300 (2006)", "300", Some(2006)),
        ("/server/Movies/300 (2007)/300 (2006).mkv", "300", Some(2006)),
        ("American.Psycho.mkv", "American.Psycho.mkv", None),
        ("American Psycho.mkv", "American Psycho.mkv", None),
        ("[rec].mkv", "[rec].mkv", None),
        ("St. Vincent (2014)", "St. Vincent", Some(2014)),
        ("Super movie(2009).mp4", "Super movie", Some(2009)),
        ("Drug War 2013.mp4", "Drug War", Some(2013)),
        (
            "My Movie (1997) - GreatestReleaseGroup 2019.mp4",
            "My Movie",
            Some(1997),
        ),
        ("First Man 2018 1080p.mkv", "First Man", Some(2018)),
        ("First Man (2018) 1080p.mkv", "First Man", Some(2018)),
        (
            "Maximum Ride - 2016 - WEBDL-1080p - x264 AC3.mkv",
            "Maximum Ride",
            Some(2016),
        ),
        // skipped: FIXME in the C# test, "Robin Hood [Multi-Subs] [2018].mkv" is not parsed yet
        (
            "3.Days.to.Kill.2014.720p.BluRay.x264.YIFY.mkv",
            "3.Days.to.Kill",
            Some(2014),
        ),
        ("3 days to kill (2005).mkv", "3 days to kill", Some(2005)),
        (
            "Rain Man 1988 REMASTERED 1080p BluRay x264 AAC - Ozlem.mp4",
            "Rain Man",
            Some(1988),
        ),
        ("My Movie 2013.12.09", "My Movie 2013.12.09", None),
        ("My Movie 2013-12-09", "My Movie 2013-12-09", None),
        ("My Movie 20131209", "My Movie 20131209", None),
        ("My Movie 2013-12-09 2013", "My Movie 2013-12-09", Some(2013)),
        ("", "", None),
    ];
    for (input, name, year) in rows {
        // The C# test runs Path.GetFileName on the input first.
        let input = Path::new(input).file_name().and_then(|f| f.to_str()).unwrap_or("");
        assert_eq!(clean_date_time(input), (name.to_owned(), year), "{input}");
    }
}

#[test]
fn kodi_format_3d() {
    let rows = [
        ("Super movie.3d.mp4", None),
        ("Super movie.3d.hsbs.mp4", Some("hsbs")),
        ("Super movie.3d.sbs.mp4", Some("sbs")),
        ("Super movie.3d.htab.mp4", Some("htab")),
        ("Super movie.3d.tab.mp4", Some("tab")),
        ("Super movie 3d hsbs.mp4", Some("hsbs")),
    ];
    for (input, expected) in rows {
        assert_eq!(format_3d(input).as_deref(), expected, "{input}");
    }
}

#[test]
fn format_3d_at_end_of_path() {
    // Directory based media (eg. DVD or BluRay folder rips) have no file extension,
    // so the 3D tag can be the last token of the path.
    let rows = [
        ("Super movie (2009) 3d hsbs", Some("hsbs")),
        ("Super movie (2009).3d.sbs", Some("sbs")),
        ("Super movie (2009) 3d htab", Some("htab")),
        ("Super movie (2009).hsbs", Some("hsbs")),
        ("Super movie (2009) 3d", None),
    ];
    for (input, expected) in rows {
        assert_eq!(format_3d(input).as_deref(), expected, "{input}");
    }
}

#[test]
fn resolve_directory_3d() {
    let result = resolve("/movies/Oblivion (2013) 3d hsbs", true, true, "").expect("directory");

    assert!(result.is_3d);
    assert_eq!(result.format_3d.as_deref(), Some("hsbs"));
}

#[test]
fn test_3d_name() {
    let result = resolve(
        "C:/Users/media/Desktop/Video Test/Movies/Oblivion/Oblivion.3d.hsbs.mkv",
        false,
        true,
        "",
    )
    .expect("file");

    assert_eq!(result.format_3d.as_deref(), Some("hsbs"));
    assert_eq!(result.name, "Oblivion");
}

#[test]
fn expanded_format_3d() {
    // These were introduced for Media Browser 3; Kodi conventions are preferred but these still need to be supported.
    let rows = [
        ("Super movie.3d.mp4", None),
        ("Super movie.3d.hsbs.mp4", Some("hsbs")),
        ("Super movie.3d.sbs.mp4", Some("sbs")),
        ("Super movie.3d.htab.mp4", Some("htab")),
        ("Super movie.3d.tab.mp4", Some("tab")),
        ("Super movie.hsbs.mp4", Some("hsbs")),
        ("Super movie.sbs.mp4", Some("sbs")),
        ("Super movie.htab.mp4", Some("htab")),
        ("Super movie.tab.mp4", Some("tab")),
        ("Super movie.sbs3d.mp4", Some("sbs3d")),
        ("Super movie.3d.mvc.mp4", Some("mvc")),
        ("Super movie [3d].mp4", None),
        ("Super movie [hsbs].mp4", Some("hsbs")),
        ("Super movie [fsbs].mp4", Some("fsbs")),
        ("Super movie [ftab].mp4", Some("ftab")),
        ("Super movie [htab].mp4", Some("htab")),
        ("Super movie [sbs3d].mp4", Some("sbs3d")),
    ];
    for (input, expected) in rows {
        assert_eq!(format_3d(input).as_deref(), expected, "{input}");
    }
}

#[test]
fn test_stubs() {
    let rows = [
        ("video.mkv", false, None),
        ("video.disc", true, None),
        ("video.dvd.disc", true, Some("dvd")),
        ("video.hddvd.disc", true, Some("hddvd")),
        ("video.bluray.disc", true, Some("bluray")),
        ("video.brrip.disc", true, Some("bluray")),
        ("video.bd25.disc", true, Some("bluray")),
        ("video.bd50.disc", true, Some("bluray")),
        ("video.vhs.disc", true, Some("vhs")),
        ("video.hdtv.disc", true, Some("tv")),
        ("video.pdtv.disc", true, Some("tv")),
        ("video.dsr.disc", true, Some("tv")),
        // The C# row expects "tv" for an empty path, but its assertion only checks the null type of a non-stub.
        ("", false, None),
    ];
    for (path, is_stub, expected) in rows {
        assert_eq!(is_stub_file(path), is_stub, "{path}");
        assert_eq!(stub_type(path).as_deref(), expected, "{path}");
    }
}

#[test]
fn test_stub_name() {
    let result = resolve(
        "C:/Users/media/Desktop/Video Test/Movies/Oblivion/Oblivion.dvd.disc",
        false,
        true,
        "",
    )
    .expect("stub");

    assert_eq!(result.name, "Oblivion");
}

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
