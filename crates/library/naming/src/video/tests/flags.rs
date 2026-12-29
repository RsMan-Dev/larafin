use super::*;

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
fn format_3d_of_plain_path_is_none() {
    assert_eq!(format_3d("/Movies/Movie (2010)/Movie.mkv"), None);
}

#[test]
fn stub_type_of_dvd_stub_is_dvd() {
    assert_eq!(stub_type("/Movies/Movie.dvd.disc").as_deref(), Some("dvd"));
}

#[test]
fn stub_type_of_video_file_is_none() {
    assert_eq!(stub_type("/Movies/Movie.dvd.mkv"), None);
}
