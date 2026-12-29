use super::*;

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

#[test]
fn resolve_series_of_plain_folder_keeps_its_name() {
    assert_eq!(resolve_series("/TV/Show Name"), ("Show Name".to_owned(), None));
}
