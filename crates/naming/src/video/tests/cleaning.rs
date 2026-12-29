use super::*;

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
fn clean_string_of_empty_name_is_none() {
    assert_eq!(clean_string(""), None);
}

#[test]
fn clean_date_time_without_year_keeps_name() {
    assert_eq!(clean_date_time("Movie"), ("Movie".to_owned(), None));
}
