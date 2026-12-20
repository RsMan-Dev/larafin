use app::models::{Item, Library, User, UserItem};
use laravel::model::create;
use laravel::testing::prelude::*;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

#[laravel::test]
async fn years_ancestors_rating_and_legacy_playing(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Séries", kind: "tvshows", paths: laravel::db::Json(vec!["/media/series".into()]) }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "heat", year: 1995 }).await?;
    let series = create!(Item { library_id: library.id, kind: "Series", name: "Severance", sort_name: "severance", year: 2022 }).await?;
    let season = create!(Item { library_id: library.id, parent_id: series.id, series_id: series.id, kind: "Season", name: "Season 1", sort_name: "season 1", index_number: 1 }).await?;
    let episode = create!(Item { library_id: library.id, parent_id: season.id, series_id: series.id, kind: "Episode", name: "Good News", sort_name: "good news", runtime_seconds: 3000 }).await?;
    let token = token(&app, &user).await;
    let get = |path: String| app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token));

    get("/Years?Recursive=true".into()).await.assert_ok().assert_json_path("TotalRecordCount", 2).assert_json_path("Items.0.Name", "2022");
    get("/Years?SortBy=SortName&SortOrder=Ascending".into()).await.assert_ok().assert_json_path("Items.0.Name", "1995");
    get("/Years?SortBy=SortName".into()).await.assert_ok().assert_json_path("Items.0.Name", "1995");
    get("/Years/1995".into()).await.assert_ok().assert_json_path("Type", "Year").assert_json_path("MovieCount", 1).assert_json_path("ChildCount", 1).assert_json_path("SortName", "0000001995");
    // Jellyfin's ids and placeholder fields for a year.
    // Jellyfin makes any year above zero when asked.
    get("/Years/1966".into()).await.assert_ok().assert_json_path("ChildCount", 0);
    get("/Years/0".into()).await.assert_status(400);
    let year = get("/Years?SortBy=SortName".into()).await.json()["Items"][0].clone();
    assert_eq!((year["MediaType"].as_str(), year["UserData"]["Key"].as_str(), year.get("IsFolder")), (Some("Unknown"), Some("Year-1995"), None));
    let id = year["Id"].as_str().unwrap().to_owned();
    get(format!("/Items/{id}")).await.assert_ok().assert_json_path("Type", "Year").assert_json_path("Name", "1995");
    let ancestors = get(format!("/Items/{}/Ancestors", episode.id.simple())).await.assert_ok().json();
    let kinds: Vec<&str> = ancestors.as_array().unwrap().iter().map(|a| a["Type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["Season", "Series", "CollectionFolder", "UserRootFolder"]);
    let clock = get("/GetUtcTime".into()).await.assert_ok().json();
    assert!(clock["RequestReceptionTime"].as_str().unwrap().ends_with('Z'), "{clock}");
    assert!(clock["ResponseTransmissionTime"].as_str().unwrap().ends_with('Z'), "{clock}");
    get(format!("/Movies/{}/Similar", series.id.simple())).await.assert_ok();

    app.post(format!("/UserItems/{}/Rating?likes=true", episode.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("Likes", true);
    app.post(format!("/PlayingItems/{}/Progress?positionTicks=6000000000", episode.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    let row = UserItem::first_where(UserItem::user_id.eq(user.id) & UserItem::item_id.eq(episode.id)).await?.unwrap();
    assert_eq!((row.position_ms, row.likes), (600_000, Some(true)));
    Ok(())
}

fn media_root() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("extras-{}", std::process::id()))
}

/// A movie folder with a trailer by suffix, one in a `Trailers` folder and a featurette.
fn extras_app() -> Application {
    let root = media_root();
    let _ = std::fs::remove_dir_all(&root);
    for file in ["movies/Alien (1979)/Alien.mkv", "movies/Alien (1979)/Alien-trailer.mkv", "movies/Alien (1979)/Trailers/teaser.mp4", "movies/Alien (1979)/Featurettes/Making of.mkv"] {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), b"").unwrap();
    }
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap()), ("FFPROBE", "/nonexistent/ffprobe")]).create()
}

#[laravel::test(app = extras_app)]
async fn extras_are_owned_by_their_movie(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let films = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["movies".into()]) }).await?;
    create!(Library { name: "Music", kind: "music", paths: laravel::db::Json(vec!["music".into()]) }).await?;
    assert_eq!(app::scan::scan(&films, "/nonexistent/ffprobe").await?.added, 1);
    let movie = Item::query().filter(Item::kind.eq("Movie")).first_or_fail().await?;
    let token = token(&app, &user).await;
    let get = |path: String| app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token));
    let id = movie.id.simple();

    // Extras stay out of listings.
    get(format!("/Items?Recursive=true&ParentId={}", films.id.simple())).await.assert_ok().assert_json_path("TotalRecordCount", 1);
    get(format!("/Items/{id}")).await.assert_ok().assert_json_path("SpecialFeatureCount", 1).assert_json_path("LocalTrailerCount", 2);
    let trailers = get(format!("/Items/{id}/LocalTrailers")).await.assert_ok().json();
    let names: Vec<&str> = trailers.as_array().unwrap().iter().map(|t| t["Name"].as_str().unwrap()).collect();
    assert_eq!(names, ["teaser", "Trailer"]);
    get("/Items/00000000000000000000000000000001/LocalTrailers".into()).await.assert_not_found();
    assert_eq!((trailers[1]["Type"].as_str(), trailers[1]["ExtraType"].as_str(), trailers[1]["MediaType"].as_str()), (Some("Trailer"), Some("Trailer"), Some("Video")));
    get(format!("/Users/{}/Items/{id}/SpecialFeatures", user.id.simple())).await.assert_ok()
        .assert_json_path("0.Name", "Making of").assert_json_path("0.ExtraType", "Featurette").assert_json_path("0.Type", "Video");
    // Jellyfin groups movies, shows and folders without a type, as its recordings folder.
    let mixed = create!(Library { name: "Recordings", kind: "", paths: laravel::db::Json(vec!["recordings".into()]) }).await?;
    create!(Library { name: "Music", kind: "music", paths: laravel::db::Json(vec!["music".into()]) }).await?;
    let options = get("/UserViews/GroupingOptions".into()).await.assert_ok().json();
    assert_eq!(options, serde_json::json!([{ "Name": "Films", "Id": films.id.simple().to_string() }, { "Name": "Recordings", "Id": mixed.id.simple().to_string() }]));

    // A vanished extra goes at the next scan; the movie stays.
    std::fs::remove_file(media_root().join("movies/Alien (1979)/Alien-trailer.mkv"))?;
    assert_eq!(app::scan::scan(&films, "/nonexistent/ffprobe").await?.removed, 0);
    get(format!("/Items/{id}/LocalTrailers")).await.assert_ok().assert_json_path("0.Name", "teaser");
    assert_eq!(Item::query().filter(Item::owner_id.eq(movie.id)).count().await?, 2);
    std::fs::remove_dir_all(media_root())?;
    Ok(())
}

fn themes_root() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("themes-{}", std::process::id()))
}

/// A show with theme songs and videos and season extras, and a movie with a numbered trailer.
fn themes_app() -> Application {
    let root = themes_root();
    let _ = std::fs::remove_dir_all(&root);
    let files = [
        "tv/Show/Season 1/Show S01E01.mkv",
        "tv/Show/Season 1/Show S01E01-sample.mkv",
        "tv/Show/Season 1/extras/making.mkv",
        "tv/Show/theme.mp3",
        "tv/Show/theme-music/Opening.flac",
        "tv/Show/backdrops/loop.mkv",
        "tv/Show/Season 2/extras/bonus.mkv",
        "tv/Show/extras/blooper.mkv",
        "movies/Up (2009)/Up (2009).mkv",
        "movies/Up (2009)/Up (2009)-trailer2.mkv",
    ];
    for file in files {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), b"").unwrap();
    }
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap()), ("FFPROBE", "/nonexistent/ffprobe")]).create()
}

#[laravel::test(app = themes_app)]
async fn theme_media_season_extras_and_renumbering(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let shows = create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["tv".into()]) }).await?;
    let films = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["movies".into()]) }).await?;
    app::scan::scan(&shows, "/nonexistent/ffprobe").await?;
    app::scan::scan(&films, "/nonexistent/ffprobe").await?;
    let find = |kind: &'static str| Item::query().filter(Item::kind.eq(kind)).first_or_fail();
    let (series, episode, movie) = (find("Series").await?, find("Episode").await?, find("Movie").await?);
    let season = Item::query().filter(Item::kind.eq("Season") & Item::index_number.eq(1)).first_or_fail().await?;
    let token = token(&app, &user).await;
    let get = |path: String| app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token));

    // Boxed: the requests' futures stay out of the test's frame while the scans run, under the 2 MiB test thread stack.
    Box::pin(async {
        // Theme songs belong to the series, sorted by name; an episode inherits them only when asked.
        let songs = get(format!("/Items/{}/ThemeSongs", series.id.simple())).await.assert_ok().json();
        let names: Vec<&str> = songs["Items"].as_array().unwrap().iter().map(|s| s["Name"].as_str().unwrap()).collect();
        assert_eq!(names, ["Opening", "Theme Song"]);
        assert_eq!((songs["Items"][1]["ExtraType"].as_str(), songs["Items"][1]["MediaType"].as_str()), (Some("ThemeSong"), Some("Audio")));
        // As Jellyfin's sortBy and sortOrder: the names reversed.
        let reversed = get(format!("/Items/{}/ThemeSongs?sortBy=Name&sortOrder=Descending", series.id.simple())).await.assert_ok().json();
        assert_eq!(reversed["Items"].as_array().unwrap().iter().map(|s| s["Name"].as_str().unwrap()).collect::<Vec<_>>(), ["Theme Song", "Opening"]);
        get(format!("/Items/{}/ThemeSongs", episode.id.simple())).await.assert_ok()
            .assert_json_path("TotalRecordCount", 0).assert_json_path("OwnerId", episode.id.simple().to_string());
        get(format!("/Items/{}/ThemeSongs?inheritFromParent=true", episode.id.simple())).await.assert_ok()
            .assert_json_path("TotalRecordCount", 2).assert_json_path("OwnerId", series.id.simple().to_string());
        get(format!("/Items/{}/ThemeSongs?inheritFromParent=true", movie.id.simple())).await.assert_ok()
            .assert_json_path("TotalRecordCount", 0).assert_json_path("OwnerId", "f27caa37e5142225cceded48f6553502");
        get(format!("/Items/{}/ThemeMedia", series.id.simple())).await.assert_ok()
            .assert_json_path("ThemeVideosResult.Items.0.ExtraType", "ThemeVideo").assert_json_path("ThemeSongsResult.TotalRecordCount", 2)
            .assert_json_path("SoundtrackSongsResult.OwnerId", "00000000000000000000000000000000");

        // Season extras go to the season, never the episode; a sample loses its suffix.
        let mut owned: Vec<String> = Item::query().filter(Item::owner_id.eq(season.id)).get().await?.into_iter().map(|i| i.name).collect();
        owned.sort();
        assert_eq!(owned, ["Show S01E01", "making"]);
        assert_eq!(Item::query().filter(Item::owner_id.eq(episode.id)).count().await?, 0);

        // As Jellyfin's SeasonResolver: a season folder of extras is an empty season owning them; an extras folder is none.
        let seasons = get(format!("/Shows/{}/Seasons?Fields=ChildCount", series.id.simple())).await.assert_ok().json();
        let listed: Vec<(&str, i64)> = seasons["Items"].as_array().unwrap().iter().map(|s| (s["Name"].as_str().unwrap(), s["ChildCount"].as_i64().unwrap())).collect();
        assert_eq!(listed, [("Season 1", 1), ("Season 2", 0)]);
        let second = Item::query().filter(Item::kind.eq("Season") & Item::index_number.eq(2)).first_or_fail().await?;
        assert_eq!(Item::query().filter(Item::owner_id.eq(second.id)).first_or_fail().await?.name, "bonus");
        assert_eq!(Item::query().filter(Item::owner_id.eq(series.id) & Item::name.eq("blooper")).count().await?, 1);
        laravel::Result::<()>::Ok(())
    })
    .await?;
    std::fs::remove_dir_all(themes_root().join("tv/Show/Season 2"))?;
    app::scan::scan(&shows, "/nonexistent/ffprobe").await?;
    assert_eq!(Item::query().filter(Item::kind.eq("Season")).count().await?, 1);

    // Extras stay out of searches but a query by ids reaches them.
    let theme = Item::query().filter(Item::extra_type.eq("ThemeSong") & Item::name.eq("Theme Song")).first_or_fail().await?;
    get("/Items?Recursive=true&IncludeItemTypes=Audio".into()).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    get(format!("/Items?Ids={}", theme.id.simple())).await.assert_ok().assert_json_path("Items.0.ExtraType", "ThemeSong");

    // A new trailer sorting first takes the plain name; the other is renumbered.
    let trailer_names = || async {
        let mut names: Vec<(String, String)> = Item::query().filter(Item::owner_id.eq(movie.id)).get().await.unwrap().into_iter().map(|i| (i.path.unwrap(), i.name)).collect();
        names.sort();
        names.into_iter().map(|(_, n)| n).collect::<Vec<_>>()
    };
    assert_eq!(trailer_names().await, ["Trailer"]);
    std::fs::write(themes_root().join("movies/Up (2009)/Up (2009)-trailer1.mkv"), b"")?;
    app::scan::scan(&films, "/nonexistent/ffprobe").await?;
    assert_eq!(trailer_names().await, ["Trailer", "Trailer 2"]);
    std::fs::remove_dir_all(themes_root())?;
    Ok(())
}

#[laravel::test]
async fn an_item_id_answers_a_year_only_when_an_item_has_that_year(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let heat = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "heat", year: 1995 }).await?;
    // A version carries a year its primary does not: its year still answers.
    create!(Item { library_id: library.id, kind: "Movie", name: "Alien", sort_name: "alien", year: 1979, primary_version_id: Some(heat.id) }).await?;
    // A stray date stored as a year still answers, without hashing every year up to it.
    create!(Item { library_id: library.id, kind: "Movie", name: "Odd", sort_name: "odd", year: 20200308 }).await?;
    let token = token(&app, &admin).await;
    let get = |path: String| app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token));
    let year = |y: i32| app::jellyfin::name_id::name_id("Year", &y.to_string()).simple().to_string();

    get(format!("/Items/{}", year(1995))).await.assert_ok().assert_json_path("Type", "Year").assert_json_path("Name", "1995");
    get(format!("/Items/{}", year(1979))).await.assert_ok().assert_json_path("Type", "Year").assert_json_path("Name", "1979");
    get(format!("/Items/{}", year(20200308))).await.assert_ok().assert_json_path("Name", "20200308");
    get(format!("/Items/{}", year(2001))).await.assert_status(404);
    get("/Items/0123456789abcdef0123456789abcdef".into()).await.assert_status(404);
    get("/LiveTv/Channels/0123456789abcdef0123456789abcdef".into()).await.assert_status(404);
    get("/LiveTv/Programs/0123456789abcdef0123456789abcdef".into()).await.assert_status(404);
    Ok(())
}
