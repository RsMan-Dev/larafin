use std::collections::BTreeMap;

use app::jobs::ScanLibrary;
use app::models::{Image, Item, Library, Person, User, LazyJson};
use laravel::db;
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

fn tmdb_app() -> Application {
    app::testing::configure().with_envs([("TMDB_API_KEY", "k"), ("TMDB_URL", "https://tmdb.test/3")]).create()
}

fn png() -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbImage::new(4, 6).write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

#[laravel::test(app = tmdb_app)]
async fn a_movie_is_identified_on_tmdb(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let http = client::fake()
        .with("tmdb.test/3/search/movie*", json!({ "results": [{ "id": 348, "title": "Alien", "release_date": "1979-05-25", "poster_path": "/p.jpg", "overview": "In space." }] }))
        .with("tmdb.test/3/movie/348/images*", json!({ "posters": [{ "file_path": "/p.jpg", "width": 4, "height": 6, "iso_639_1": "en" }], "backdrops": [{ "file_path": "/b.jpg" }] }))
        .with("tmdb.test/3/movie/348*", json!({ "id": 348, "title": "Alien", "original_title": "Alien", "original_language": "en", "release_date": "1979-05-25", "overview": "In space.",
            "tagline": "No one can hear you scream.", "vote_average": 8.2, "runtime": 117, "genres": [{ "name": "Horror" }],
            "production_companies": [{ "name": "Brandywine" }], "external_ids": { "imdb_id": "tt0078748" }, "poster_path": "/p.jpg", "backdrop_path": null,
            "credits": { "cast": [{ "name": "Sigourney Weaver", "character": "Ripley", "order": 0, "profile_path": "/s.jpg" }], "crew": [{ "name": "Ridley Scott", "job": "Director" }, { "name": "Dan O'Bannon", "job": "Screenplay" }, { "name": "Gardner Fox", "job": "Gaffer" }] } }))
        .with("image.tmdb.org/*", client::response().body(png()))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let viewer = User::factory().create().await?;
    let (t, v) = (token(&app, &admin).await, token(&app, &viewer).await);
    let movie = create!(Item { kind: "Movie", name: "alien.1979", sort_name: "alien" }).await?;
    let id = movie.id.simple().to_string();
    let query = json!({ "SearchInfo": { "Name": "Alien", "Year": 1979 }, "ItemId": id });

    app.post("/Items/RemoteSearch/Movie").header("authorization", format!("MediaBrowser Token=\"{}\"", v)).json(query.clone()).await.assert_ok();
    let found = app.post("/Items/RemoteSearch/Movie").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(query).await.assert_ok().json();
    assert_eq!(found[0]["ProviderIds"]["Tmdb"], "348", "{found}");
    assert_eq!(found[0]["ProductionYear"], 1979);
    assert_eq!(found[0]["ImageUrl"], "https://image.tmdb.org/t/p/original/p.jpg");
    http.assert_sent(|r| r.url().contains("query=Alien") && r.url().contains("year=1979") && r.url().contains("api_key=k"));

    app.post(format!("/Items/RemoteSearch/Apply/{id}?ReplaceAllImages=true")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(found[0].clone()).await.assert_no_content();
    let shown = app.get(format!("/Items/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(shown["Name"], "Alien");
    assert_eq!(shown["ProductionYear"], 1979);
    assert_eq!(shown["OriginalLanguage"], "en");
    assert_eq!(shown["ProviderIds"]["Imdb"], "tt0078748");
    assert_eq!(shown["Genres"], json!(["Horror"]));
    let people = shown["People"].as_array().unwrap();
    assert!(people.iter().any(|p| p["Name"] == "Sigourney Weaver" && p["Role"] == "Ripley" && p["Type"] == "Actor"), "{shown}");
    assert!(people.iter().any(|p| p["Name"] == "Ridley Scott" && p["Type"] == "Director"), "{shown}");
    assert!(people.iter().any(|p| p["Name"] == "Dan O'Bannon" && p["Type"] == "Writer"), "{shown}");
    assert_eq!(people.len(), 3, "{shown}");
    assert!(shown["ImageTags"]["Primary"].is_string());
    app.get(format!("/Items/{id}/Images/Primary")).await.assert_ok();

    let images = app.get(format!("/Items/{id}/RemoteImages?type=Primary")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(images["TotalRecordCount"], 1);
    app.post(format!("/Items/{id}/RemoteImages/Download?type=Backdrop&imageUrl=https://image.tmdb.org/t/p/original/b.jpg")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.post(format!("/Items/{id}/RemoteImages/Download?type=Backdrop&imageUrl=http://127.0.0.1/x.jpg")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_bad_request();
    app.get(format!("/Items/{id}/ExternalIdInfos")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("0.Key", "Imdb");
    app.get(format!("/Items/{id}/RemoteImages/Providers")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("0.Name", "TheMovieDb");
    Ok(())
}

#[laravel::test(app = tmdb_app)]
async fn refresh_with_replace_all_metadata_asks_tmdb_again(app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with("tmdb.test/3/movie/348*", json!({ "id": 348, "title": "Alien (Director's Cut)", "release_date": "1979-05-25", "overview": "In space." }))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    // With a Primary picture, a plain refresh has nothing to ask TMDB for.
    let primary = Image { kind: "Primary".into(), disk: "local".into(), path: "images/alien.png".into(), ..Default::default() };
    let movie = create!(Item { kind: "Movie", name: "Alien", sort_name: "alien", provider_ids: Some(LazyJson::from(BTreeMap::from([("Tmdb".to_owned(), "348".to_owned())]))), images: Some(LazyJson::from(vec![primary])) }).await?;
    let id = movie.id.simple().to_string();

    app.post(format!("/Items/{id}/Refresh")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    http.assert_nothing_sent();
    app.post(format!("/Items/{id}/Refresh?ReplaceAllMetadata=true")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    http.assert_sent(|r| r.url().contains("tmdb.test/3/movie/348"));
    let shown = app.get(format!("/Items/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(shown["Name"], "Alien (Director's Cut)");
    Ok(())
}

#[laravel::test]
async fn replace_all_metadata_empties_the_tags_and_studios_not_locked(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let movie = create!(Item { kind: "Movie", name: "Frieren", sort_name: "frieren", tags: Some(LazyJson::from(vec!["Isekai".to_owned()])), studios: Some(LazyJson::from(vec!["Madhouse".to_owned()])) }).await?;
    let locked = create!(Item { kind: "Movie", name: "Frieren", sort_name: "frieren", tags: Some(LazyJson::from(vec!["Isekai".to_owned()])), locked_fields: Some(LazyJson::from(vec!["Tags".to_owned()])) }).await?;
    app.post(format!("/Items/{}/Refresh?ReplaceAllMetadata=true", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.post(format!("/Items/{}/Refresh?ReplaceAllMetadata=true", locked.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    let movie = Item::find(movie.id).await?.unwrap();
    assert!(movie.tags.as_ref().is_none_or(|t| t.value().is_empty()));
    assert!(movie.studios.as_ref().is_none_or(|s| s.value().is_empty()));
    let locked = Item::find(locked.id).await?.unwrap();
    assert_eq!(locked.tags.as_ref().map(|t| t.value().clone()), Some(vec!["Isekai".to_owned()]));
    Ok(())
}

#[laravel::test(app = tmdb_app)]
async fn a_failed_person_photo_keeps_the_person_without_image(app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with("tmdb.test/3/movie/348*", json!({ "id": 348, "title": "Alien", "release_date": "1979-05-25", "overview": "In space.", "poster_path": null, "backdrop_path": null,
            "credits": { "cast": [{ "name": "Sigourney Weaver", "character": "Ripley", "order": 0, "profile_path": "/s.jpg" }], "crew": [] } }))
        .with("image.tmdb.org/t/p/original/s.jpg*", client::response().status(500))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let movie = create!(Item { kind: "Movie", name: "Alien", sort_name: "alien" }).await?;
    let id = movie.id.simple().to_string();

    app.post(format!("/Items/RemoteSearch/Apply/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "ProviderIds": { "Tmdb": "348" } })).await.assert_no_content();
    http.assert_sent(|r| r.url().contains("image.tmdb.org/t/p/original/s.jpg"));
    assert!(Person::first_where(Person::name.eq("Sigourney Weaver")).await?.is_some_and(|p| p.images.is_none()));
    Ok(())
}

#[laravel::test(app = tmdb_app)]
async fn refresh_with_replace_all_metadata_keeps_existing_images(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let http = client::fake()
        .with("tmdb.test/3/movie/348*", json!({ "id": 348, "title": "Alien", "release_date": "1979-05-25", "overview": "In space.", "poster_path": "/p.jpg", "backdrop_path": "/b.jpg",
            "credits": { "cast": [{ "name": "Sigourney Weaver", "character": "Ripley", "order": 0, "profile_path": "/s.jpg" }], "crew": [] } }))
        .with("image.tmdb.org/t/p/original/b.jpg*", client::response().body(png()))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let old = Image { kind: "Primary".into(), disk: "local".into(), path: "images/uploads/old.png".into(), ..Default::default() };
    create!(Person { name: "Sigourney Weaver", images: Some(db::Json(vec![old.clone()])) }).await?;
    let movie = create!(Item { kind: "Movie", name: "Alien", sort_name: "alien", provider_ids: Some(LazyJson::from(BTreeMap::from([("Tmdb".to_owned(), "348".to_owned())]))),
        images: Some(LazyJson::from(vec![old])) }).await?;
    let id = movie.id.simple().to_string();

    app.post(format!("/Items/{id}/Refresh?ReplaceAllMetadata=true")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    http.assert_not_sent(|r| r.url().contains("/p.jpg") || r.url().contains("/s.jpg"));
    http.assert_sent(|r| r.url().contains("/b.jpg"));
    Ok(())
}

#[laravel::test]
async fn without_a_key_jellyfins_public_key_is_sent(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("tmdb.test/3/search/tv*", json!({ "results": [] })).prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let query = json!({ "SearchInfo": { "Name": "Alien" } });
    app.post("/Items/RemoteSearch/Series").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(query).await.assert_ok().assert_json_path("", json!([]));
    http.assert_sent(|r| r.url().contains("api_key=4219e299c89411838049ab0dab19ebd5"));
    Ok(())
}

#[laravel::test]
async fn refreshing_a_series_refreshes_its_seasons_and_episodes(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let series = create!(Item { kind: "Series", name: "Frieren", sort_name: "frieren" }).await?;
    let season = create!(Item { kind: "Season", name: "Saison 1", sort_name: "saison 1", parent_id: Some(series.id), series_id: Some(series.id) }).await?;
    let episode = create!(Item { kind: "Episode", name: "Fin", sort_name: "fin", parent_id: Some(season.id), series_id: Some(series.id) }).await?;
    let queue = laravel::queue::fake();
    app.post(format!("/Items/{}/Refresh", series.id.simple())).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_no_content();
    let jobs: Vec<_> = queue.pushed::<app::jobs::RefreshItem>().iter().map(|p| (p.job().item_id, p.job().alone)).collect();
    assert_eq!(jobs[0], (series.id, true));
    assert_eq!(jobs.len(), 3);
    assert!(jobs.contains(&(season.id, true)) && jobs.contains(&(episode.id, true)));
    Ok(())
}

#[laravel::test]
async fn refresh_passes_regenerate_trickplay_to_the_job(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let movie = create!(Item { kind: "Movie", name: "Alien", sort_name: "alien" }).await?;
    let queue = laravel::queue::fake();
    app.post(format!("/Items/{}/Refresh?MetadataRefreshMode=FullRefresh&RegenerateTrickplay=true", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_no_content();
    app.post(format!("/Items/{}/Refresh", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_no_content();
    assert_eq!(queue.pushed::<app::jobs::RefreshItem>().iter().map(|p| p.job().regenerate_trickplay).collect::<Vec<_>>(), [true, false]);
    Ok(())
}

#[laravel::test]
async fn refresh_with_a_full_image_refresh_runs_the_full_refresh(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let movie = create!(Item { kind: "Movie", name: "Alien", sort_name: "alien" }).await?;
    let queue = laravel::queue::fake();
    app.post(format!("/Items/{}/Refresh?ImageRefreshMode=FullRefresh", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_no_content();
    app.post(format!("/Items/{}/Refresh", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_no_content();
    assert_eq!(queue.pushed::<app::jobs::RefreshItem>().iter().map(|p| p.job().full_refresh).collect::<Vec<_>>(), [true, false]);
    Ok(())
}

#[laravel::test]
async fn user_refreshes_are_queued_on_the_high_queue(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let movie = create!(Item { kind: "Movie", name: "Alien", sort_name: "alien" }).await?;
    let series = create!(Item { kind: "Series", name: "Show", sort_name: "show" }).await?;
    let queue = laravel::queue::fake();
    app.post(format!("/Items/{}/Refresh", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{t}\"")).await.assert_no_content();
    app.post(format!("/Items/{}", series.id.simple())).header("authorization", format!("MediaBrowser Token=\"{t}\"")).json(json!({ "DisplayOrder": "Absolute" })).await.assert_no_content();
    assert_eq!(queue.pushed::<app::jobs::RefreshItem>().iter().map(|p| p.queue()).collect::<Vec<_>>(), ["high", "high"]);
    Ok(())
}

#[laravel::test]
async fn a_series_display_order_change_is_stored_and_refreshed_in_full(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let series = create!(Item { kind: "Series", name: "Show", sort_name: "show" }).await?;
    let movie = create!(Item { kind: "Movie", name: "Alien", sort_name: "alien" }).await?;
    let queue = laravel::queue::fake();
    app.post(format!("/Items/{}", series.id.simple())).header("authorization", format!("MediaBrowser Token=\"{t}\"")).json(json!({ "DisplayOrder": "Absolute" })).await.assert_no_content();
    app.post(format!("/Items/{}", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{t}\"")).json(json!({ "DisplayOrder": "Absolute" })).await.assert_no_content();
    assert_eq!(Item::find(series.id).await?.unwrap().display_order.as_deref(), Some("Absolute"));
    assert_eq!(queue.pushed::<app::jobs::RefreshItem>().iter().map(|p| p.job().full_refresh).collect::<Vec<_>>(), [true]);
    Ok(())
}

/// A show folder with one empty episode, a fake ffprobe, and the media root the scan reads.
fn shows_app() -> Application {
    let file = shows_root().join("tv/Show (2020)/Season 1/Show S01E01.mkv");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "").unwrap();
    let probe = shows_root().join("ffprobe.sh");
    std::fs::write(&probe, "#!/bin/sh\necho '{\"format\":{\"duration\":\"60\"}}'").unwrap();
    std::fs::set_permissions(&probe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    app::testing::configure()
        .with_envs([
            ("TMDB_API_KEY", "k"),
            ("TMDB_URL", "https://tmdb.test/3"),
            ("MEDIA_ROOT", shows_root().to_str().unwrap()),
            ("FFPROBE", probe.to_str().unwrap()),
        ])
        .create()
}

fn shows_root() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("identify-{}", std::process::id()))
}

#[laravel::test(app = shows_app)]
async fn a_scanned_series_is_identified_on_tmdb(_app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let _http = client::fake()
        .with("tmdb.test/3/search/tv*", json!({ "results": [{ "id": 77, "name": "The Show", "first_air_date": "2020-01-01" }] }))
        .with("tmdb.test/3/tv/77/season/1/episode/1*", json!({ "id": 901, "name": "Pilot", "overview": "First.", "air_date": "2020-01-02", "vote_average": 7.5, "still_path": "/e.jpg" }))
        .with("tmdb.test/3/tv/77/season/1*", json!({ "overview": "S1.", "air_date": "2020-01-02", "poster_path": "/s.jpg" }))
        .with("tmdb.test/3/tv/77*", json!({ "id": 77, "name": "The Show", "overview": "A show.", "first_air_date": "2020-01-01", "genres": [{ "name": "Drama" }], "credits": { "cast": [], "crew": [] } }))
        .with("image.tmdb.org/*", client::response().body(png()))
        .prevent_stray_requests();
    let library = create!(Library { name: "Shows", kind: "tvshows", paths: db::Json(vec!["tv".into()]) }).await?;
    ScanLibrary { library_id: library.id }.dispatch().await?;

    let series = Item::query().filter(Item::kind.eq("Series")).first_or_fail().await?;
    assert_eq!(series.name, "The Show");
    assert_eq!(series.overview.as_deref(), Some("A show."));
    assert_eq!(series.provider_ids.as_ref().unwrap().get("Tmdb").map(String::as_str), Some("77"));
    let season = Item::query().filter(Item::kind.eq("Season")).first_or_fail().await?;
    assert_eq!(season.overview.as_deref(), Some("S1."));
    let episode = Item::query().filter(Item::kind.eq("Episode")).first_or_fail().await?;
    assert_eq!(episode.name, "Pilot");
    assert_eq!(episode.overview.as_deref(), Some("First."));
    assert!(episode.images.as_ref().is_some_and(|l| l.iter().any(|i| i.kind == "Primary")));
    let _ = std::fs::remove_dir_all(shows_root());
    Ok(())
}

#[laravel::test(app = tmdb_app)]
async fn remote_trailers_put_the_user_language_first(app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with("tmdb.test/3/movie/348*", json!({ "id": 348, "title": "Alien", "release_date": "1979-05-25", "videos": { "results": [
            { "site": "YouTube", "type": "Trailer", "key": "en1", "name": "Trailer", "iso_639_1": "en" },
            { "site": "YouTube", "type": "Trailer", "key": "fr1", "name": "Bande-annonce", "iso_639_1": "fr" },
            { "site": "Vimeo", "type": "Trailer", "key": "x", "iso_639_1": "fr" } ] } }))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let viewer = User::factory().create().await?;
    let (t, v) = (token(&app, &admin).await, token(&app, &viewer).await);
    let movie = create!(Item { kind: "Movie", name: "alien.1979", sort_name: "alien" }).await?;
    let id = movie.id.simple().to_string();
    app.post("/Users/Configuration").header("authorization", format!("MediaBrowser Token=\"{}\"", v)).json(json!({ "AudioLanguagePreference": "fre" })).await.assert_no_content();
    app.post(format!("/Items/RemoteSearch/Apply/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "ProviderIds": { "Tmdb": "348" } })).await.assert_no_content();

    http.assert_sent(|r| r.url().contains("include_video_language="));
    let admin_shown = app.get(format!("/Items/{id}?Fields=RemoteTrailers")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(admin_shown["RemoteTrailers"].as_array().unwrap().len(), 2, "{admin_shown}");
    assert_eq!(admin_shown["RemoteTrailers"][0]["Url"], "https://www.youtube.com/watch?v=en1", "{admin_shown}");
    let shown = app.get(format!("/Items/{id}?Fields=RemoteTrailers")).header("authorization", format!("MediaBrowser Token=\"{}\"", v)).await.assert_ok().json();
    assert_eq!(shown["RemoteTrailers"][0]["Url"], "https://www.youtube.com/watch?v=fr1", "{shown}");
    Ok(())
}

#[laravel::test]
async fn a_content_type_is_kept_by_folder_and_offered_by_the_editor(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let auth = format!("MediaBrowser Token=\"{t}\"");
    let heat = create!(Item { kind: "Movie", name: "Heat", sort_name: "heat", path: "films/Heat/Heat.mkv".to_owned() }).await?;
    let copy = create!(Item { kind: "Movie", name: "Heat copy", sort_name: "heat copy", path: "films/Heat/Heat-copy.mkv".to_owned() }).await?;
    let other = create!(Item { kind: "Movie", name: "Other", sort_name: "other", path: "films/Other.mkv".to_owned() }).await?;
    app.post(format!("/Items/{}/ContentType?contentType=movies", heat.id.simple())).header("authorization", &auth).await.assert_no_content();
    let editor = app.get(format!("/Items/{}/MetadataEditor", copy.id.simple())).header("authorization", &auth).await.assert_ok().json();
    assert_eq!(editor["ContentType"], json!("movies"));
    assert_eq!(editor["ContentTypeOptions"], json!([{ "Name": "Inherit", "Value": "" }, { "Name": "Movies", "Value": "movies" }, { "Name": "Shows", "Value": "tvshows" }]));
    app.post(format!("/Items/{}/ContentType?contentType=", heat.id.simple())).header("authorization", &auth).await.assert_no_content();
    let editor = app.get(format!("/Items/{}/MetadataEditor", copy.id.simple())).header("authorization", &auth).await.assert_ok().json();
    assert!(editor["ContentType"].is_null());
    // An entry keyed by item id (older) moves to the item's folder; the folder above offers a type to its items.
    app::jellyfin::api::dashboard::save("contenttypes", &json!({ (heat.id.simple().to_string()): "movies" })).await?;
    let editor = app.get(format!("/Items/{}/MetadataEditor", copy.id.simple())).header("authorization", &auth).await.assert_ok().json();
    assert_eq!(editor["ContentType"], json!("movies"));
    app.post(format!("/Items/{}/ContentType?contentType=", heat.id.simple())).header("authorization", &auth).await.assert_no_content();
    app.post(format!("/Items/{}/ContentType?contentType=tvshows", other.id.simple())).header("authorization", &auth).await.assert_no_content();
    let editor = app.get(format!("/Items/{}/MetadataEditor", heat.id.simple())).header("authorization", &auth).await.assert_ok().json();
    assert!(editor["ContentType"].is_null());
    assert_eq!(editor["ContentTypeOptions"], json!([]));
    Ok(())
}

#[laravel::test(app = tmdb_app)]
async fn a_person_detail_is_refreshed_from_tmdb_once(app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with("tmdb.test/3/search/person*", json!({ "results": [{ "id": 31, "name": "Sigourney Weaver", "profile_path": "/s.jpg" }] }))
        .with("tmdb.test/3/person/31*", json!({ "id": 31, "biography": "An actress.", "profile_path": "/s.jpg" }))
        .with("image.tmdb.org/t/p/original/s.jpg*", client::response().body(png()))
        .prevent_stray_requests();
    let user = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &user).await;
    let person = create!(Person { name: "Sigourney Weaver" }).await?;
    let id = person.id.simple().to_string();
    let detail = app.get(format!("/Items/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(detail["Overview"], "An actress.");
    http.assert_sent(|r| r.url().contains("person/31"));
    let again = app.get(format!("/Items/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(again["Overview"], "An actress.");
    Ok(())
}

#[laravel::test]
async fn a_person_detail_without_a_tmdb_key_asks_nothing(app: Application) -> laravel::Result<()> {
    let http = client::fake().prevent_stray_requests();
    let user = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &user).await;
    let person = create!(Person { name: "Sigourney Weaver" }).await?;
    let detail = app.get(format!("/Items/{}", person.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert!(detail.get("Overview").is_none());
    http.assert_not_sent(|_| true);
    Ok(())
}
