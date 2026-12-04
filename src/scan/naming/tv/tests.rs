use std::path::Path;

use super::*;

// Ports of Jellyfin.Naming.Tests/TV/*.cs (TvParserHelpersTest is out of scope). Rows keep the C# order.

fn episode(path: &str) -> Option<Episode> {
    resolve_episode(path, false, None, None, None, true)
}

fn parsed(path: &str) -> EpisodePath {
    parse_episode_path(path, false, None, None, None, true)
}

#[test]
fn absolute_episode_number() {
    let rows = [
        ("The Simpsons/12.avi", 12),
        ("The Simpsons/The Simpsons 12.avi", 12),
        ("The Simpsons/The Simpsons 82.avi", 82),
        ("The Simpsons/The Simpsons 112.avi", 112),
        ("The Simpsons/Foo_ep_02.avi", 2),
        ("The Simpsons/The Simpsons 889.avi", 889),
        ("The Simpsons/The Simpsons 101.avi", 101),
    ];
    for (path, episode_number) in rows {
        let result = resolve_episode(path, false, None, None, Some(true), true);
        assert_eq!(result.and_then(|e| e.episode), Some(episode_number), "{path}");
    }
}

#[test]
fn daily_episode() {
    let rows = [
        ("/server/anything_1996.11.14.mp4", "anything", 1996, 11, 14),
        ("/server/anything_1996-11-14.mp4", "anything", 1996, 11, 14),
        (
            "/server/james.corden.2017.04.20.anne.hathaway.720p.hdtv.x264-crooks.mkv",
            "james.corden",
            2017,
            4,
            20,
        ),
        ("/server/ABC News 2018_03_24_19_00_00.mkv", "ABC News", 2018, 3, 24),
        ("/server/Jeopardy 2023 07 14 HDTV x264 AC3.mkv", "Jeopardy", 2023, 7, 14),
        // TODO: ("/server/anything_14.11.1996.mp4", "anything", 1996, 11, 14),
        // TODO: ("/server/A Daily Show - (2015-01-15) - Episode Name - [720p].mkv", "A Daily Show", 2015, 1, 15),
        // TODO: ("/server/Last Man Standing_KTLADT_2018_05_25_01_28_00.wtv", "Last Man Standing", 2018, 5, 25),
    ];
    for (path, series_name, year, month, day) in rows {
        let result = episode(path).expect(path);
        assert_eq!(result.season, None, "{path}");
        assert_eq!(result.episode, None, "{path}");
        assert_eq!(
            (result.year, result.month, result.day),
            (Some(year), Some(month), Some(day)),
            "{path}"
        );
        assert!(
            result
                .series_name
                .as_deref()
                .unwrap_or("")
                .eq_ignore_ascii_case(series_name),
            "{path}"
        );
    }
}

#[test]
fn episode_number() {
    let rows = [
        ("Season 21/One Piece 1001", 1001),
        (
            "Watchmen (2019)/Watchmen 1x03 [WEBDL-720p][EAC3 5.1][h264][-TBS] - She Was Killed by Space Junk.mkv",
            3,
        ),
        (
            "The Daily Show/The Daily Show 25x22 - [WEBDL-720p][AAC 2.0][x264] Noah Baumbach-TBS.mkv",
            22,
        ),
        (
            "Castle Rock 2x01 Que el rio siga su curso [WEB-DL HULU 1080p h264 Dual DD5.1 Subs].mkv",
            1,
        ),
        (
            "After Life 1x06 Episodio 6 [WEB-DL NF 1080p h264 Dual DD 5.1 Sub].mkv",
            6,
        ),
        ("Season 02/S02E03 blah.avi", 3),
        ("Season 2/02x03 - 02x04 - 02x15 - Ep Name.mp4", 3),
        ("Season 02/02x03 - x04 - x15 - Ep Name.mp4", 3),
        ("Season 1/01x02 blah.avi", 2),
        ("Season 1/S01x02 blah.avi", 2),
        ("Season 1/S01E02 blah.avi", 2),
        ("Season 2/Elementary - 02x03-04-15 - Ep Name.mp4", 3),
        ("Season 1/S01xE02 blah.avi", 2),
        ("Season 1/seriesname S01E02 blah.avi", 2),
        ("Season 2/Episode - 16.avi", 16),
        ("Season 2/Episode 16.avi", 16),
        ("Season 2/Episode 16 - Some Title.avi", 16),
        ("Season 2/16 Some Title.avi", 16),
        ("Season 2/16 - 12 Some Title.avi", 16),
        ("Season 2/7 - 12 Angry Men.avi", 7),
        ("Season 1/seriesname 01x02 blah.avi", 2),
        ("Season 25/The Simpsons.S25E09.Steal this episode.mp4", 9),
        ("Season 1/seriesname S01x02 blah.avi", 2),
        ("Season 2/Elementary - 02x03 - 02x04 - 02x15 - Ep Name.mp4", 3),
        ("Season 1/seriesname S01xE02 blah.avi", 2),
        ("Season 02/Elementary - 02x03 - x04 - x15 - Ep Name.mp4", 3),
        ("Season 02/Elementary - 02x03x04x15 - Ep Name.mp4", 3),
        ("Season 2/02x03-04-15 - Ep Name.mp4", 3),
        ("Season 02/02x03-E15 - Ep Name.mp4", 3),
        ("Season 02/Elementary - 02x03-E15 - Ep Name.mp4", 3),
        ("Season 1/Elementary - S01E23-E24-E26 - The Woman.mp4", 23),
        ("Season 2009/S2009E23-E24-E26 - The Woman.mp4", 23),
        ("Season 2009/2009x02 blah.avi", 2),
        ("Season 2009/S2009x02 blah.avi", 2),
        ("Season 2009/S2009E02 blah.avi", 2),
        ("Season 2009/seriesname 2009x02 blah.avi", 2),
        ("Season 2009/Elementary - 2009x03x04x15 - Ep Name.mp4", 3),
        ("Season 2009/2009x03x04x15 - Ep Name.mp4", 3),
        ("Season 2009/Elementary - 2009x03-E15 - Ep Name.mp4", 3),
        ("Season 2009/S2009xE02 blah.avi", 2),
        ("Season 2009/Elementary - S2009E23-E24-E26 - The Woman.mp4", 23),
        ("Season 2009/seriesname S2009xE02 blah.avi", 2),
        ("Season 2009/2009x03-E15 - Ep Name.mp4", 3),
        ("Season 2009/seriesname S2009E02 blah.avi", 2),
        ("Season 2009/2009x03 - 2009x04 - 2009x15 - Ep Name.mp4", 3),
        ("Season 2009/2009x03 - x04 - x15 - Ep Name.mp4", 3),
        ("Season 2009/seriesname S2009x02 blah.avi", 2),
        ("Season 2009/Elementary - 2009x03 - 2009x04 - 2009x15 - Ep Name.mp4", 3),
        ("Season 2009/Elementary - 2009x03-04-15 - Ep Name.mp4", 3),
        ("Season 2009/2009x03-04-15 - Ep Name.mp4", 3),
        ("Season 2009/Elementary - 2009x03 - x04 - x15 - Ep Name.mp4", 3),
        ("Season 1/02 - blah-02 a.avi", 2),
        ("Season 1/02 - blah.avi", 2),
        ("Season 2/02 - blah 14 blah.avi", 2),
        ("Season 2/02.avi", 2),
        ("Season 2/2. Infestation.avi", 2),
        (
            "The Wonder Years/The.Wonder.Years.S04.PDTV.x264-JCH/The Wonder Years s04e07 Christmas Party NTSC PDTV.avi",
            7,
        ),
        ("Running Man/Running Man S2017E368.mkv", 368),
        ("Season 2/[HorribleSubs] Hunter X Hunter - 136 [720p].mkv", 136), // triple digit episode number
        ("Log Horizon 2/[HorribleSubs] Log Horizon 2 - 03 [720p].mkv", 3), // digit in series name
        ("Season 1/seriesname 05.mkv", 5), // no hyphen between series name and episode number
        ("[BBT-RMX] Ranma ½ - 154 [50AC421A].mkv", 154), // hyphens in the pre-name info, triple digit episode number
        ("Season 2/Episode 21 - 94 Meetings.mp4", 21), // Title starts with a number
        (
            "/The.Legend.of.Condor.Heroes.2017.V2.web-dl.1080p.h264.aac-hdctv/The.Legend.of.Condor.Heroes.2017.E07.V2.web-dl.1080p.h264.aac-hdctv.mkv",
            7,
        ),
        ("Season 3/The Series Season 3 Episode 9 - The title.avi", 9),
        ("Season 3/The Series S3 E9 - The title.avi", 9),
        ("Season 3/S003 E009.avi", 9),
        ("Season 3/Season 3 Episode 9.avi", 9),
        (
            "[VCB-Studio] Re Zero kara Hajimeru Isekai Seikatsu [21][Ma10p_1080p][x265_flac].mkv",
            21,
        ),
        (
            "[CASO&Sumisora][Oda_Nobuna_no_Yabou][04][BDRIP][1920x1080][x264_AAC][7620E503].mp4",
            4,
        ),
        ("Case Closed (1996-2007)/Case Closed - 317.mkv", 317), // triple digit episode number
        ("Season 2/Hunter X Hunter - 101.mkv", 101),            // triple digit episode number without brackets
        ("Season 1/Show Name - 1234 [720p].mkv", 1234),         // four digit episode number with quality tag
                                                                // TODO: ("Season 2/16 12 Some Title.avi", 16),
                                                                // TODO: ("Season 4/Uchuu.Senkan.Yamato.2199.E03.avi", 3),
                                                                // TODO: ("Season 2/7 12 Angry Men.avi", 7),
                                                                // TODO: ("Season 02/02x03x04x15 - Ep Name.mp4", 2),
    ];
    for (path, expected) in rows {
        assert_eq!(parsed(path).episode, Some(expected), "{path}");
    }
}

#[test]
fn episode_number_without_season() {
    let rows = [
        (8, "The Simpsons/The Simpsons.S25E08.Steal this episode.mp4"),
        (2, "The Simpsons/The Simpsons - 02 - Ep Name.avi"),
        (2, "The Simpsons/02.avi"),
        (2, "The Simpsons/02 - Ep Name.avi"),
        (2, "The Simpsons/02-Ep Name.avi"),
        (2, "The Simpsons/02.EpName.avi"),
        (2, "The Simpsons/The Simpsons - 02.avi"),
        (2, "The Simpsons/The Simpsons - 02 Ep Name.avi"),
        (7, "GJ Club (2013)/GJ Club - 07.mkv"),
        (317, "Case Closed (1996-2007)/Case Closed - 317.mkv"),
        // TODO: (2, r"The Simpsons/The Simpsons 5 - 02 - Ep Name.avi"),
        // TODO: (2, r"The Simpsons/The Simpsons 5 - 02 Ep Name.avi"),
        // TODO: (7, r"Seinfeld/Seinfeld 0807 The Checks.avi"),
        // This is not supported anymore after removing the episode number 365+ hack from EpisodePathParser
        // TODO: (13, r"Case Closed (1996-2007)/Case Closed - 13.mkv"),
    ];
    for (episode_number, path) in rows {
        assert_eq!(episode(path).and_then(|e| e.episode), Some(episode_number), "{path}");
    }
}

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
fn season_path_parser() {
    let rows = [
        ("/Drive/Season 1", "/Drive", Some(1), true),
        ("/Drive/SEASON 1", "/Drive", Some(1), true),
        ("/Drive/Staffel 1", "/Drive", Some(1), true),
        ("/Drive/STAFFEL 1", "/Drive", Some(1), true),
        ("/Drive/Stagione 1", "/Drive", Some(1), true),
        ("/Drive/STAGIONE 1", "/Drive", Some(1), true),
        ("/Drive/sæson 1", "/Drive", Some(1), true),
        ("/Drive/SÆSON 1", "/Drive", Some(1), true),
        ("/Drive/Temporada 1", "/Drive", Some(1), true),
        ("/Drive/TEMPORADA 1", "/Drive", Some(1), true),
        ("/Drive/series 1", "/Drive", Some(1), true),
        ("/Drive/SERIES 1", "/Drive", Some(1), true),
        ("/Drive/Kausi 1", "/Drive", Some(1), true),
        ("/Drive/KAUSI 1", "/Drive", Some(1), true),
        ("/Drive/Säsong 1", "/Drive", Some(1), true),
        ("/Drive/SÄSONG 1", "/Drive", Some(1), true),
        ("/Drive/Seizoen 1", "/Drive", Some(1), true),
        ("/Drive/SEIZOEN 1", "/Drive", Some(1), true),
        ("/Drive/Seasong 1", "/Drive", Some(1), true),
        ("/Drive/SEASONG 1", "/Drive", Some(1), true),
        ("/Drive/Sezon 1", "/Drive", Some(1), true),
        ("/Drive/SEZON 1", "/Drive", Some(1), true),
        ("/Drive/sezona 1", "/Drive", Some(1), true),
        ("/Drive/SEZONA 1", "/Drive", Some(1), true),
        ("/Drive/sezóna 1", "/Drive", Some(1), true),
        ("/Drive/SEZÓNA 1", "/Drive", Some(1), true),
        ("/Drive/Sezonul 1", "/Drive", Some(1), true),
        ("/Drive/SEZONUL 1", "/Drive", Some(1), true),
        ("/Drive/시즌 1", "/Drive", Some(1), true),
        ("/Drive/シーズン 1", "/Drive", Some(1), true),
        ("/Drive/сезон 1", "/Drive", Some(1), true),
        ("/Drive/Сезон 1", "/Drive", Some(1), true),
        ("/Drive/СЕЗОН 1", "/Drive", Some(1), true),
        ("/Drive/Season 10", "/Drive", Some(10), true),
        ("/Drive/Season 100", "/Drive", Some(100), true),
        ("/Drive/s1", "/Drive", Some(1), true),
        ("/Drive/S1", "/Drive", Some(1), true),
        ("/Drive/Season 2", "/Drive", Some(2), true),
        ("/Drive/Season 02", "/Drive", Some(2), true),
        ("/Drive/Seinfeld/S02", "/Seinfeld", Some(2), true),
        ("/Drive/Seinfeld/2", "/Seinfeld", Some(2), true),
        ("/Drive/Seinfeld Season 2", "/Drive", None, false),
        ("/Drive/Season 2009", "/Drive", Some(2009), true),
        ("/Drive/Season1", "/Drive", Some(1), true),
        (
            "The Wonder Years/The.Wonder.Years.S04.PDTV.x264-JCH",
            "/The Wonder Years",
            Some(4),
            true,
        ),
        ("/Drive/Season 7 (2016)", "/Drive", Some(7), true),
        ("/Drive/Staffel 7 (2016)", "/Drive", Some(7), true),
        ("/Drive/Stagione 7 (2016)", "/Drive", Some(7), true),
        ("/Drive/Stargate SG-1/Season 1", "/Drive/Stargate SG-1", Some(1), true),
        (
            "/Drive/Stargate SG-1/Stargate SG-1 Season 1",
            "/Drive/Stargate SG-1",
            Some(1),
            true,
        ),
        ("/Drive/Season (8)", "/Drive", None, false),
        ("/Drive/3.Staffel", "/Drive", Some(3), true),
        ("/Drive/s06e05", "/Drive", None, false),
        (
            "/Drive/The.Legend.of.Condor.Heroes.2017.V2.web-dl.1080p.h264.aac-hdctv",
            "/Drive",
            None,
            false,
        ),
        ("/Drive/extras", "/Drive", Some(0), true),
        ("/Drive/EXTRAS", "/Drive", Some(0), true),
        ("/Drive/specials", "/Drive", Some(0), true),
        ("/Drive/SPECIALS", "/Drive", Some(0), true),
        ("/Drive/Episode 1 Season 2", "/Drive", None, false),
        ("/Drive/Episode 1 SEASON 2", "/Drive", None, false),
        (
            "/media/YouTube/Devyn Johnston/2024-01-24 4070 Ti SUPER in under 7 minutes",
            "/media/YouTube/Devyn Johnston",
            None,
            false,
        ),
        (
            "/media/YouTube/Devyn Johnston/2025-01-28 5090 vs 2 SFF Cases",
            "/media/YouTube/Devyn Johnston",
            None,
            false,
        ),
        ("/Drive/202401244070", "/Drive", None, false),
        (
            "/Drive/Drive.S01.2160p.WEB-DL.DDP5.1.H.265-XXXX",
            "/Drive",
            Some(1),
            true,
        ),
        (
            "The Wonder Years/The.Wonder.Years.S04.1080p.PDTV.x264-JCH",
            "/The Wonder Years",
            Some(4),
            true,
        ),
        (
            "The Wonder Years/[The.Wonder.Years.S04.1080p.PDTV.x264-JCH]",
            "/The Wonder Years",
            Some(4),
            true,
        ),
        (
            "The Wonder Years/The.Wonder.Years [S04][1080p.PDTV.x264-JCH]",
            "/The Wonder Years",
            Some(4),
            true,
        ),
        (
            "The Wonder Years/The Wonder Years Season 01 1080p",
            "/The Wonder Years",
            Some(1),
            true,
        ),
    ];
    for (path, parent, season, is_season_folder) in rows {
        let result = parse_season_path(path, Some(parent), true, true);
        assert_eq!(result.season.is_some(), result.success, "{path}");
        assert_eq!(result.season, season, "{path}");
        assert_eq!(result.is_season_folder, is_season_folder, "{path}");
    }
}

#[test]
fn season_path_parser_mixed_library() {
    let rows = [
        ("/Drive/300 Collection/300 (2006)", "/Drive/300 Collection", None, false),
        (
            "/Drive/300 Collection/300 Rise of an Empire",
            "/Drive/300 Collection",
            None,
            false,
        ),
        ("/Drive/300 Collection/1", "/Drive/300 Collection", None, false),
        ("/Drive/300 Collection/300 Disc 1", "/Drive/300 Collection", None, false),
        (
            "/Drive/28 Years Later Collection/28 Days Later",
            "/Drive/28 Years Later Collection",
            None,
            false,
        ),
        (
            "/Drive/28 Years Later Collection/28 Weeks Later (2007)",
            "/Drive/28 Years Later Collection",
            None,
            false,
        ),
        (
            "/Drive/28 Years Later Collection/28 Years Later 2025",
            "/Drive/28 Years Later Collection",
            None,
            false,
        ),
        ("/Drive/300 Collection/Season 1", "/Drive/300 Collection", Some(1), true),
        (
            "/Drive/28 Years Later Collection/Season 01",
            "/Drive/28 Years Later Collection",
            Some(1),
            true,
        ),
        ("/Drive/300 Collection/S01", "/Drive/300 Collection", Some(1), true),
        ("/Drive/300 Collection/S1", "/Drive/300 Collection", Some(1), true),
    ];
    for (path, parent, season, is_season_folder) in rows {
        let result = parse_season_path(path, Some(parent), false, false);
        assert_eq!(result.season.is_some(), result.success, "{path}");
        assert_eq!(result.season, season, "{path}");
        assert_eq!(result.is_season_folder, is_season_folder, "{path}");
    }
}

#[test]
fn series_path_parser_parse() {
    let rows = [
        ("The.Show.S01", "The.Show"),
        ("/The.Show.S01", "The.Show"),
        ("/some/place/The.Show.S01", "The.Show"),
        ("/something/The.Show.S01", "The.Show"),
        ("The Show Season 10", "The Show"),
        ("The Show S01E01", "The Show"),
        ("The Show S01E01 Episode", "The Show"),
        ("/something/The Show/Season 1", "The Show"),
        ("/something/The Show/S01", "The Show"),
    ];
    for (path, name) in rows {
        assert_eq!(parse_series_path(path).as_deref(), Some(name), "{path}");
    }
}

#[test]
fn series_path_parser_resolution_pattern_is_not_a_series() {
    let rows = ["/media/Jujutsu Kaisen (BD_1280x720)", "/media/Show.1920x1080.BluRay"];
    for path in rows {
        assert_eq!(parse_series_path(path), None, "{path}");
    }
}

#[test]
fn series_resolver_resolve() {
    let rows = [
        ("The.Show.S01", "The Show"),
        ("The.Show.S01.COMPLETE", "The Show"),
        ("S.H.O.W.S01", "S.H.O.W"),
        ("The.Show.P.I.S01", "The Show P.I"),
        ("The_Show_Season_1", "The Show"),
        ("/something/The_Show/Season 10", "The Show"),
        ("The Show", "The Show"),
        ("/some/path/The Show", "The Show"),
        ("/some/path/The Show s02e10 720p hdtv", "The Show"),
        ("/some/path/The Show s02e10 the episode 720p hdtv", "The Show"),
        ("/some/path/1923 (2022)", "1923"),
        // A dotted acronym keeps its dots when it follows words, whether they are space or dot separated
        (
            "/some/path/Marvel's Agents of S.H.I.E.L.D.",
            "Marvel's Agents of S.H.I.E.L.D.",
        ),
        ("Marvel's.Agents.of.S.H.I.E.L.D.", "Marvel's Agents of S.H.I.E.L.D."),
        ("The.Show.S.H.O.W", "The Show S.H.O.W"),
        ("/some/path/Dawson's Creek", "Dawson's Creek"),
        (
            "/media/Bunker.S03.1080p.PULSAR.WEB-DL.DDP5.1.Atmos.H.264-showWEB",
            "Bunker",
        ),
        (
            "/media/Outer.Colony.S01.1080p.NOVA.WEB-DL.DDP5.1.H.264.HUN.ENG-QUASAR",
            "Outer Colony",
        ),
    ];
    for (path, name) in rows {
        assert_eq!(resolve_series(path).0, name, "{path}");
    }
}
