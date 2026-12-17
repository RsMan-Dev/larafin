use super::*;

const SERIES: &str = r#"{"data":{"id":81189,"name":"Breaking Bad","overview":"Base.","year":"2008","score":2254.5,
    "originalNetwork":{"name":"AMC"},"genres":[{"name":"Drama"},{"name":"Crime"}],
    "contentRatings":[{"country":"gbr","name":"18"},{"country":"usa","name":"TV-MA"}],
    "translations":{"overviewTranslations":[{"language":"fra","overview":"Un prof de chimie."},{"language":"eng","overview":"English."}],"nameTranslations":[]},
    "artworks":[{"image":"/banners/posters/1.jpg","type":2,"language":"eng","score":5},
        {"image":"/banners/posters/2.jpg","type":2,"language":"fra","score":1},
        {"image":"/banners/fanart/3.jpg","type":3,"language":null,"score":9},
        {"image":"http://evil.example/x.jpg","type":1,"language":null,"score":1},
        {"image":"/banners/logo.png","type":23,"language":"fra","score":2}],
    "seasons":[{"id":1,"number":1,"type":{"type":"official"}},{"id":2,"number":1,"type":{"type":"dvd"}},{"id":3,"number":2,"type":{"type":"official"}}]}}"#;

fn series() -> Series {
    serde_json::from_str::<Envelope<Series>>(SERIES).unwrap().data
}

#[test]
fn series_fields_are_extracted() {
    let value = series_fields(&series(), 81189, "fra", "usa");
    assert_eq!(value["Overview"], "Un prof de chimie.");
    assert_eq!(value["OriginalTitle"], "Breaking Bad");
    assert!(value.get("CommunityRating").is_none());
    assert_eq!(value["ProductionYear"], 2008);
    assert_eq!(value["Genres"], json!(["Drama", "Crime"]));
    assert_eq!(value["Studios"], json!([{ "Name": "AMC" }]));
    assert_eq!(value["OfficialRating"], "TV-MA");
    assert_eq!(value["ProviderIds"], json!({ "Tvdb": "81189" }));
    assert_eq!(series_fields(&series(), 1, "fra", "gbr")["OfficialRating"], "18");
}

#[test]
fn translation_falls_back_to_english_then_base() {
    assert_eq!(series_fields(&series(), 1, "deu", "usa")["Overview"], "English.");
    assert_eq!(series_fields(&series(), 1, "eng", "usa")["Overview"], "English.");
    assert_eq!(text(None, Some("Base."), "fra").as_deref(), Some("Base."));
    assert_eq!(text(None, None, "fra"), None);
}

#[test]
fn empty_lists_and_null_fields_are_left_out() {
    let bare: Series = serde_json::from_str(r#"{"name":"X","genres":[],"contentRatings":[],"seasons":[],"artworks":[]}"#).unwrap();
    let value = series_fields(&bare, 2, "eng", "usa");
    assert!(value.get("Genres").is_none() && value.get("Studios").is_none() && value.get("OfficialRating").is_none());
    assert!(value.get("Overview").is_none() && value.get("ProductionYear").is_none());
}

#[test]
fn images_follow_type_and_language() {
    let images = images(&series().artworks, SERIES_ART, "fra");
    let kinds: Vec<(&str, &str)> = images.iter().map(|image| (image.kind.as_str(), image.url.as_str())).collect();
    assert_eq!(
        kinds,
        vec![
            ("Primary", "https://artworks.thetvdb.com/banners/posters/2.jpg"),
            ("Backdrop", "https://artworks.thetvdb.com/banners/fanart/3.jpg"),
            ("Logo", "https://artworks.thetvdb.com/banners/logo.png"),
        ]
    );
    assert_eq!(images[0].language.as_deref(), Some("fra"));
}

#[test]
fn series_artwork_types_come_by_slug() {
    let types: Vec<ArtworkType> = serde_json::from_str::<Envelope<Vec<ArtworkType>>>(
        r#"{"data":[{"id":1,"name":"Banner","recordType":"series","slug":"banner"},{"id":2,"name":"Poster","recordType":"series","slug":"poster"},
        {"id":3,"name":"Background","recordType":"series","slug":"background"},{"id":23,"name":"Clear Logo","recordType":"series","slug":"clearlogo"},
        {"id":7,"name":"Season Poster","recordType":"season","slug":"poster"},{"id":9,"name":"Other","recordType":"series","slug":null}]}"#,
    )
    .unwrap()
    .data;
    assert_eq!(series_art(&types), vec![(1, "Banner"), (2, "Primary"), (3, "Backdrop"), (23, "Logo")]);
}

#[test]
fn season_is_the_official_order() {
    let series = series();
    assert_eq!(season_id(&series, 1), Some(1));
    assert_eq!(season_id(&series, 2), Some(3));
    assert_eq!(season_id(&series, 9), None);
}

#[test]
fn a_season_reads_its_translations_as_a_list_an_object_or_null() {
    for (translations, expected) in [
        (r#"[{"language":"fra","name":"Saison 1","overview":"Saison.","isPrimary":false},{"overview":"Sans langue."}]"#, "Saison."),
        (r#"{"overviewTranslations":[{"language":"fra","overview":"Saison."}]}"#, "Saison."),
        ("null", "Base."),
    ] {
        let season: Season = serde_json::from_str(&format!(r#"{{"overview":"Base.","translations":{translations}}}"#)).unwrap();
        assert_eq!(season_fields(&season, 7, "fra")["Overview"], expected);
    }
}

#[test]
fn season_and_episode_fields() {
    let season: Season = serde_json::from_str(r#"{"overview":"S.","image":"/banners/s.jpg","translations":null}"#).unwrap();
    assert_eq!(season_fields(&season, 7, "fra"), json!({ "Overview": "S.", "ProviderIds": { "Tvdb": "7" } }));
    let episode: Episode = serde_json::from_str(
        r#"{"overview":"Base.","image":"/banners/episodes/1.jpg","aired":"2008-01-20","translations":{"overviewTranslations":[{"language":"fra","overview":"Épisode."}]}}"#,
    )
    .unwrap();
    let value = episode_fields(&episode, 349232, "fra");
    assert_eq!(value["Overview"], "Épisode.");
    assert_eq!(value["ProductionYear"], 2008);
    assert_eq!(value["ProviderIds"]["Tvdb"], "349232");
    assert_eq!(single("Thumb", episode.image.as_deref())[0].url, "https://artworks.thetvdb.com/banners/episodes/1.jpg");
    assert!(single("Thumb", Some("http://evil.example/x.jpg")).is_empty());
}

#[test]
fn language_codes_and_names() {
    assert_eq!(iso3("fr"), "fra");
    assert_eq!(iso3(" fra "), "fra");
    assert_eq!(iso3("EN"), "eng");
    assert_eq!(normalize("Mr. Robot"), normalize("mr robot"));
    assert_eq!(normalize("Mr. Robot"), "mrrobot");
    assert_eq!(id_of(&json!("123")), Some(123));
    assert_eq!(id_of(&json!(123)), Some(123));
    assert_eq!(year("2008-01-20"), Some(2008));
    assert_eq!(year(""), None);
}
