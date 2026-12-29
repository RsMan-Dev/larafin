use super::*;

#[test]
fn episode_path_parser() {
    let rows = [
        ("/media/Foo/Foo-S01E01", true, "Foo", 1, 1),
        ("/media/Foo - S04E011", true, "Foo", 4, 11),
        ("/media/Foo/Foo s01x01", true, "Foo", 1, 1),
        ("/media/Foo (2019)/Season 4/Foo (2019).S04E03", true, "Foo (2019)", 4, 3),
        (r"D:\media\Foo\Foo-S01E01", true, "Foo", 1, 1),
        (r"D:\media\Foo - S04E011", true, "Foo", 4, 11),
        (r"D:\media\Foo\Foo s01x01", true, "Foo", 1, 1),
        (
            r"D:\media\Foo (2019)\Season 4\Foo (2019).S04E03",
            true,
            "Foo (2019)",
            4,
            3,
        ),
        (
            "/Season 2/Elementary - 02x03-04-15 - Ep Name.mp4",
            false,
            "Elementary",
            2,
            3,
        ),
        ("/Season 1/seriesname S01E02 blah.avi", false, "seriesname", 1, 2),
        (
            "/Running Man/Running Man S2017E368.mkv",
            false,
            "Running Man",
            2017,
            368,
        ),
        ("/Season 1/seriesname 01x02 blah.avi", false, "seriesname", 1, 2),
        (
            "/Season 25/The Simpsons.S25E09.Steal this episode.mp4",
            false,
            "The Simpsons",
            25,
            9,
        ),
        ("/Season 1/seriesname S01x02 blah.avi", false, "seriesname", 1, 2),
        (
            "/Season 2/Elementary - 02x03 - 02x04 - 02x15 - Ep Name.mp4",
            false,
            "Elementary",
            2,
            3,
        ),
        ("/Season 1/seriesname S01xE02 blah.avi", false, "seriesname", 1, 2),
        (
            "/Season 02/Elementary - 02x03 - x04 - x15 - Ep Name.mp4",
            false,
            "Elementary",
            2,
            3,
        ),
        (
            "/Season 02/Elementary - 02x03x04x15 - Ep Name.mp4",
            false,
            "Elementary",
            2,
            3,
        ),
        (
            "/Season 02/Elementary - 02x03-E15 - Ep Name.mp4",
            false,
            "Elementary",
            2,
            3,
        ),
        (
            "/Season 1/Elementary - S01E23-E24-E26 - The Woman.mp4",
            false,
            "Elementary",
            1,
            23,
        ),
        (
            "/The Wonder Years/The.Wonder.Years.S04.PDTV.x264-JCH/The Wonder Years s04e07 Christmas Party NTSC PDTV.avi",
            false,
            "The Wonder Years",
            4,
            7,
        ),
        (
            "/The.Sopranos/Season 3/The Sopranos Season 3 Episode 09 - The Telltale Moozadell.avi",
            false,
            "The Sopranos",
            3,
            9,
        ),
        // TODO: ("/Castle Rock 2x01 Que el rio siga su curso [WEB-DL HULU 1080p h264 Dual DD5.1 Subs].mkv", "Castle Rock", 2, 1),
        // TODO: ("/After Life 1x06 Episodio 6 [WEB-DL NF 1080p h264 Dual DD 5.1 Sub].mkv", "After Life", 1, 6),
        // TODO: ("/Season 4/Uchuu.Senkan.Yamato.2199.E03.avi", "Uchuu Senkan Yamoto 2199", 4, 3),
        // TODO: ("The Daily Show/The Daily Show 25x22 - [WEBDL-720p][AAC 2.0][x264] Noah Baumbach-TBS.mkv", "The Daily Show", 25, 22),
        // TODO: ("Watchmen (2019)/Watchmen 1x03 [WEBDL-720p][EAC3 5.1][h264][-TBS] - She Was Killed by Space Junk.mkv", "Watchmen (2019)", 1, 3),
        // TODO: ("/The.Legend.of.Condor.Heroes.2017.V2.web-dl.1080p.h264.aac-hdctv/The.Legend.of.Condor.Heroes.2017.E07.V2.web-dl.1080p.h264.aac-hdctv.mkv", "The Legend of Condor Heroes 2017", 1, 7),
    ];
    for (path, is_directory, name, season, episode) in rows {
        let result = parse_episode_path(path, is_directory, None, None, None, true);
        assert!(result.success, "{path}");
        assert_eq!(result.series_name.as_deref(), Some(name), "{path}");
        assert_eq!(result.season, Some(season), "{path}");
        assert_eq!(result.episode, Some(episode), "{path}");
    }
}

#[test]
fn episode_path_parser_different_expressions_parameters() {
    let result = parse_episode_path("/test/01-03.avi", false, Some(true), Some(true), None, true);
    assert!(result.success);
}

#[test]
fn episode_path_parser_false_positive_pixel_rate() {
    assert!(!parsed("Series Special (1920x1080).mkv").success);
}

#[test]
fn episode_resolver_wrong_extension() {
    assert_eq!(episode("test.mp3"), None);
}

#[test]
fn episode_resolver_wrong_extension_stub() {
    let result = episode("dvd.disc").expect("stub");
    assert!(result.is_stub);
}

// A by-date expression without date formats: the match alone is a success (the C# DateTime.TryParse fallback only sets the date).
#[test]
fn episode_path_parser_empty_date_parsers() {
    let expression = EpisodeExpression {
        by_date: true,
        ..EpisodeExpression::new(r"(([0-9]{4})-([0-9]{2})-([0-9]{2}) [0-9]{2}:[0-9]{2}:[0-9]{2})")
    };
    assert!(parse_expression("ABC_2019_10_21 11:00:00", &expression).success);
}

#[test]
fn ending_episode_number() {
    let rows = [
        ("Season 1/4x01 – 20 Hours in America (1).mkv", None),
        ("Season 1/01x02 blah.avi", None),
        ("Season 1/S01x02 blah.avi", None),
        ("Season 1/S01E02 blah.avi", None),
        ("Season 1/S01xE02 blah.avi", None),
        ("Season 1/seriesname 01x02 blah.avi", None),
        ("Season 1/seriesname S01x02 blah.avi", None),
        ("Season 1/seriesname S01E02 blah.avi", None),
        ("Season 1/seriesname S01xE02 blah.avi", None),
        ("Season 2/02x03 - 04 Ep Name.mp4", None),
        ("Season 2/My show name 02x03 - 04 Ep Name.mp4", None),
        ("Season 2/Elementary - 02x03 - 02x04 - 02x15 - Ep Name.mp4", Some(15)),
        ("Season 2/02x03 - 02x04 - 02x15 - Ep Name.mp4", Some(15)),
        ("Season 2/02x03-04-15 - Ep Name.mp4", Some(15)),
        ("Season 2/Elementary - 02x03-04-15 - Ep Name.mp4", Some(15)),
        ("Season 02/02x03-E15 - Ep Name.mp4", Some(15)),
        ("Season 02/Elementary - 02x03-E15 - Ep Name.mp4", Some(15)),
        ("Season 02/02x03 - x04 - x15 - Ep Name.mp4", Some(15)),
        ("Season 02/Elementary - 02x03 - x04 - x15 - Ep Name.mp4", Some(15)),
        ("Season 02/02x03x04x15 - Ep Name.mp4", Some(15)),
        ("Season 02/Elementary - 02x03x04x15 - Ep Name.mp4", Some(15)),
        ("Season 1/Elementary - S01E23-E24-E26 - The Woman.mp4", Some(26)),
        ("Season 1/S01E23-E24-E26 - The Woman.mp4", Some(26)),
        // Four Digits seasons
        ("Season 2009/2009x02 blah.avi", None),
        ("Season 2009/S2009x02 blah.avi", None),
        ("Season 2009/S2009E02 blah.avi", None),
        ("Season 2009/S2009xE02 blah.avi", None),
        ("Season 2009/seriesname 2009x02 blah.avi", None),
        ("Season 2009/seriesname S2009x02 blah.avi", None),
        ("Season 2009/seriesname S2009E02 blah.avi", None),
        ("Season 2009/seriesname S2009xE02 blah.avi", None),
        (
            "Season 2009/Elementary - 2009x03 - 2009x04 - 2009x15 - Ep Name.mp4",
            Some(15),
        ),
        ("Season 2009/2009x03 - 2009x04 - 2009x15 - Ep Name.mp4", Some(15)),
        ("Season 2009/2009x03-04-15 - Ep Name.mp4", Some(15)),
        ("Season 2009/Elementary - 2009x03-04-15 - Ep Name.mp4", Some(15)),
        ("Season 2009/2009x03-E15 - Ep Name.mp4", Some(15)),
        ("Season 2009/Elementary - 2009x03-E15 - Ep Name.mp4", Some(15)),
        ("Season 2009/2009x03 - x04 - x15 - Ep Name.mp4", Some(15)),
        ("Season 2009/Elementary - 2009x03 - x04 - x15 - Ep Name.mp4", Some(15)),
        ("Season 2009/2009x03x04x15 - Ep Name.mp4", Some(15)),
        ("Season 2009/Elementary - 2009x03x04x15 - Ep Name.mp4", Some(15)),
        ("Season 2009/Elementary - S2009E23-E24-E26 - The Woman.mp4", Some(26)),
        ("Season 2009/S2009E23-E24-E26 - The Woman.mp4", Some(26)),
        // Without season number
        ("Season 1/02 - blah.avi", None),
        ("Season 2/02 - blah 14 blah.avi", None),
        ("Season 1/02 - blah-02 a.avi", None),
        ("Season 2/02.avi", None),
        ("Season 1/02-03 - blah.avi", Some(3)),
        ("Season 2/02-04 - blah 14 blah.avi", Some(4)),
        ("Season 1/02-05 - blah-02 a.avi", Some(5)),
        ("Season 2/02-04.avi", Some(4)),
        ("Season 2 /[HorribleSubs] Hunter X Hunter - 136[720p].mkv", None),
        // With format specification that must not be detected as ending episode number
        ("Season 1/series-s09e14-1080p.mkv", None),
        ("Season 1/series-s09e14-720p.mkv", None),
        ("Season 1/series-s09e14-720i.mkv", None),
        ("Season 1/MOONLIGHTING_s01e01-e04.mkv", Some(4)),
        ("Season 1/MOONLIGHTING_s01e01-e04", Some(4)),
        // Hyphenated numbers in the episode title must not be read as an episode range
        ("Season 1/S01E01 The 6-10 to Lubbock [WEBRip-1080p][AV1 Opus].mkv", None),
        ("Season 5/S05E23 11-59 [HDTV-1080p][x265 AC3].mkv", None),
        ("Season 5/S05E23 11-59 [HDTV-1080p][HEVC AC3].mkv", None),
        ("Season 1/S01E01 1-23-45 [Bluray-1080p][AV1 Opus].mkv", None),
        // Episode markers in the episode title must not be read as an episode range
        (
            "Season 03/Star Trek Enterprise (2001) - S03E21 - E2 (1080p BluRay x265).mkv",
            None,
        ),
        ("Season 02/Series Name (2001) - S02E10 - E5 [WEBRip-1080p].mkv", None),
    ];
    for (filename, expected) in rows {
        assert_eq!(parsed(filename).ending_episode, expected, "{filename}");
    }
}

#[test]
fn season_number_from_episode_file() {
    let rows = [
        (
            "The Daily Show/The Daily Show 25x22 - [WEBDL-720p][AAC 2.0][x264] Noah Baumbach-TBS.mkv",
            Some(25),
        ),
        ("/Show/Season 02/S02E03 blah.avi", Some(2)),
        ("Season 1/seriesname S01x02 blah.avi", Some(1)),
        ("Season 1/S01x02 blah.avi", Some(1)),
        ("Season 1/seriesname S01xE02 blah.avi", Some(1)),
        ("Season 1/01x02 blah.avi", Some(1)),
        ("Season 1/S01E02 blah.avi", Some(1)),
        ("Season 1/S01xE02 blah.avi", Some(1)),
        ("Season 1/seriesname 01x02 blah.avi", Some(1)),
        ("Season 1/seriesname S01E02 blah.avi", Some(1)),
        ("Season 2/Elementary - 02x03 - 02x04 - 02x15 - Ep Name.mp4", Some(2)),
        ("Season 2/02x03 - 02x04 - 02x15 - Ep Name.mp4", Some(2)),
        ("Season 2/02x03-04-15 - Ep Name.mp4", Some(2)),
        ("Season 2/Elementary - 02x03-04-15 - Ep Name.mp4", Some(2)),
        ("Season 02/02x03-E15 - Ep Name.mp4", Some(2)),
        ("Season 02/Elementary - 02x03-E15 - Ep Name.mp4", Some(2)),
        ("Season 02/02x03 - x04 - x15 - Ep Name.mp4", Some(2)),
        ("Season 02/Elementary - 02x03 - x04 - x15 - Ep Name.mp4", Some(2)),
        ("Season 02/02x03x04x15 - Ep Name.mp4", Some(2)),
        ("Season 02/Elementary - 02x03x04x15 - Ep Name.mp4", Some(2)),
        ("Season 1/Elementary - S01E23-E24-E26 - The Woman.mp4", Some(1)),
        ("Season 1/S01E23-E24-E26 - The Woman.mp4", Some(1)),
        ("Season 25/The Simpsons.S25E09.Steal this episode.mp4", Some(25)),
        ("The Simpsons/The Simpsons.S25E09.Steal this episode.mp4", Some(25)),
        ("2016/Season s2016e1.mp4", Some(2016)),
        ("2016/Season 2016x1.mp4", Some(2016)),
        ("Season 2009/2009x02 blah.avi", Some(2009)),
        ("Season 2009/S2009x02 blah.avi", Some(2009)),
        ("Season 2009/S2009E02 blah.avi", Some(2009)),
        ("Season 2009/S2009xE02 blah.avi", Some(2009)),
        ("Season 2009/seriesname 2009x02 blah.avi", Some(2009)),
        ("Season 2009/seriesname S2009x02 blah.avi", Some(2009)),
        ("Season 2009/seriesname S2009E02 blah.avi", Some(2009)),
        (
            "Season 2009/Elementary - 2009x03 - 2009x04 - 2009x15 - Ep Name.mp4",
            Some(2009),
        ),
        ("Season 2009/2009x03 - 2009x04 - 2009x15 - Ep Name.mp4", Some(2009)),
        ("Season 2009/2009x03-04-15 - Ep Name.mp4", Some(2009)),
        ("Season 2009/Elementary - 2009x03 - x04 - x15 - Ep Name.mp4", Some(2009)),
        ("Season 2009/2009x03x04x15 - Ep Name.mp4", Some(2009)),
        ("Season 2009/Elementary - 2009x03x04x15 - Ep Name.mp4", Some(2009)),
        ("Season 2009/Elementary - S2009E23-E24-E26 - The Woman.mp4", Some(2009)),
        ("Season 2009/S2009E23-E24-E26 - The Woman.mp4", Some(2009)),
        ("Series/1-12 - The Woman.mp4", Some(1)),
        ("Running Man/Running Man S2017E368.mkv", Some(2017)),
        ("Case Closed (1996-2007)/Case Closed - 317.mkv", None),
        // TODO: (r"Seinfeld/Seinfeld 0807 The Checks.avi", 8),
    ];
    for (path, expected) in rows {
        assert_eq!(episode(path).and_then(|e| e.season), expected, "{path}");
    }
}

#[test]
fn simple_episode() {
    let rows = [
        ("/server/anything_s01e02.mp4", "anything", Some(1), Some(2), None),
        ("/server/anything_s1e2.mp4", "anything", Some(1), Some(2), None),
        ("/server/anything_s01.e02.mp4", "anything", Some(1), Some(2), None),
        ("/server/anything_102.mp4", "anything", Some(1), Some(2), None),
        ("/server/anything_1x02.mp4", "anything", Some(1), Some(2), None),
        (
            "/server/The Walking Dead 4x01.mp4",
            "The Walking Dead",
            Some(4),
            Some(1),
            None,
        ),
        (
            "/server/the_simpsons-s02e01_18536.mp4",
            "the_simpsons",
            Some(2),
            Some(1),
            None,
        ),
        ("/server/Temp/S01E02 foo.mp4", "", Some(1), Some(2), None),
        ("Series/4x12 - The Woman.mp4", "", Some(4), Some(12), None),
        ("Series/LA X, Pt. 1_s06e32.mp4", "LA X, Pt. 1", Some(6), Some(32), None),
        (
            "[Baz-Bar]Foo - [1080p][Multiple Subtitle]/[Baz-Bar] Foo - 05 [1080p][Multiple Subtitle].mkv",
            "Foo",
            None,
            Some(5),
            None,
        ),
        (
            "/Foo/The.Series.Name.S01E04.WEBRip.x264-Baz[Bar]/the.series.name.s01e04.webrip.x264-Baz[Bar].mkv",
            "The.Series.Name",
            Some(1),
            Some(4),
            None,
        ),
        (
            "Love.Death.and.Robots.S01.1080p.NF.WEB-DL.DDP5.1.x264-NTG/Love.Death.and.Robots.S01E01.Sonnies.Edge.1080p.NF.WEB-DL.DDP5.1.x264-NTG.mkv",
            "Love.Death.and.Robots",
            Some(1),
            Some(1),
            None,
        ),
        (
            "[YuiSubs] Tensura Nikki - Tensei Shitara Slime Datta Ken/[YuiSubs] Tensura Nikki - Tensei Shitara Slime Datta Ken - 12 (NVENC H.265 1080p).mkv",
            "Tensura Nikki - Tensei Shitara Slime Datta Ken",
            None,
            Some(12),
            None,
        ),
        (
            "[Baz-Bar]Foo - 01 - 12[1080p][Multiple Subtitle]/[Baz-Bar] Foo - 05 [1080p][Multiple Subtitle].mkv",
            "Foo",
            None,
            Some(5),
            None,
        ),
        ("Series/4-12 - The Woman.mp4", "", Some(4), Some(12), Some(12)),
        // TODO: (r"E:\Anime\Yahari Ore no Seishun Love Comedy wa Machigatteiru\Yahari Ore no Seishun Love Comedy wa Machigatteiru. Zoku\Oregairu Zoku 11 - Hayama Hayato Always Renconds to Everyone's Expectations..mkv", "Yahari Ore no Seishun Love Comedy wa Machigatteiru", None, Some(11), None),
        // TODO: (r"/Library/Series/The Grand Tour (2016)/Season 1/S01E01 The Holy Trinity.mkv", "The Grand Tour", Some(1), Some(1), None),
    ];
    for (path, series_name, season, episode_number, ending) in rows {
        let result = episode(path).expect(path);
        assert_eq!(result.season, season, "{path}");
        assert_eq!(result.episode, episode_number, "{path}");
        assert!(
            result
                .series_name
                .as_deref()
                .unwrap_or("")
                .eq_ignore_ascii_case(series_name),
            "{path}"
        );
        assert_eq!(result.path, path);
        assert_eq!(
            result.container.as_deref(),
            Path::new(path).extension().and_then(|e| e.to_str()),
            "{path}"
        );
        assert_eq!(result.format_3d, None, "{path}");
        assert!(!result.is_3d, "{path}");
        assert!(!result.is_stub, "{path}");
        assert_eq!(result.stub_type, None, "{path}");
        assert_eq!(result.ending_episode, ending, "{path}");
        assert!(!result.by_date, "{path}");
    }
}

#[test]
fn episode_path_parser_of_empty_path_is_not_successful() {
    let result = parsed("");
    assert!(!result.success);
    assert_eq!(result.episode, None);
}
