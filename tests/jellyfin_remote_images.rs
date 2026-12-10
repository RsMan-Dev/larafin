use std::collections::BTreeMap;

use app::models::{Item, User, LazyJson};
use laravel::http::client;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

fn tmdb_app() -> Application {
    app::testing::configure().with_envs([("TMDB_API_KEY", "k"), ("TMDB_URL", "https://tmdb.test/3")]).create()
}

fn auth(token: &str) -> String {
    format!("MediaBrowser Token=\"{token}\"")
}

fn keys(list: &Value) -> Vec<String> {
    list.as_array().unwrap().iter().map(|e| e["Key"].as_str().unwrap().to_owned()).collect()
}

#[laravel::test(app = tmdb_app)]
async fn tmdb_pictures_are_filtered_sorted_and_typed(app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with("tmdb.test/3/movie/348/images*", json!({
            "posters": [
                { "file_path": "/fr.jpg", "width": 1000, "height": 1426, "vote_average": 5.0, "vote_count": 2, "iso_639_1": "fr" },
                { "file_path": "/en.jpg", "width": 1000, "height": 1426, "vote_average": 8.0, "vote_count": 1, "iso_639_1": "en" },
                { "file_path": "/de.jpg", "width": 1000, "height": 1426, "vote_average": 9.0, "vote_count": 1, "iso_639_1": "de" },
                { "file_path": "/xx.jpg", "width": 1000, "height": 1426, "vote_average": 1.0, "vote_count": 1, "iso_639_1": "xx" }],
            "backdrops": [
                { "file_path": "/nolang.jpg", "width": 1920, "height": 1080, "vote_average": 3.0, "vote_count": 1, "iso_639_1": null },
                { "file_path": "/b.jpg", "width": 1920, "height": 1080, "vote_average": 2.0, "vote_count": 1, "iso_639_1": "en" }] }))
        .with("omdbapi.com*", json!({ "Response": "False" }))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    app.post("/Startup/Configuration").header("authorization", auth(&t)).json(json!({ "PreferredMetadataLanguage": "fr" })).await.assert_no_content();
    let movie = create!(Item { kind: "Movie", name: "Alien", sort_name: "alien", provider_ids: Some(LazyJson::from(BTreeMap::from([("Tmdb".to_owned(), "348".to_owned()), ("Imdb".to_owned(), "tt0078748".to_owned())]))) }).await?;
    let id = movie.id.simple().to_string();

    let primary = app.get(format!("/Items/{id}/RemoteImages?type=Primary")).header("authorization", auth(&t)).await.assert_ok().json();
    assert_eq!(primary["TotalRecordCount"], 3, "{primary}");
    let images = primary["Images"].as_array().unwrap();
    assert_eq!(images.iter().map(|i| i["Language"].as_str().unwrap()).collect::<Vec<_>>(), ["fr", "en", ""], "{primary}");
    assert_eq!(images[0]["ThumbnailUrl"], "https://image.tmdb.org/t/p/w500/fr.jpg");
    assert_eq!(images[0]["Url"], "https://image.tmdb.org/t/p/original/fr.jpg");
    assert_eq!(images[0]["RatingType"], "Score");
    assert_eq!(images[0]["Height"], 1426);
    assert_eq!(images[0]["Width"], 1000);
    assert!(images[0].get("Type").is_some_and(|t| t == "Primary"));

    let all = app.get(format!("/Items/{id}/RemoteImages?type=Primary&includeAllLanguages=true")).header("authorization", auth(&t)).await.assert_ok().json();
    assert_eq!(all["TotalRecordCount"], 4, "{all}");
    assert!(all["Images"].as_array().unwrap().iter().any(|i| i["Language"] == "de"), "{all}");

    let thumb = app.get(format!("/Items/{id}/RemoteImages?type=Thumb")).header("authorization", auth(&t)).await.assert_ok().json();
    assert_eq!(thumb["TotalRecordCount"], 1, "{thumb}");
    assert_eq!(thumb["Images"][0]["ThumbnailUrl"], "https://image.tmdb.org/t/p/w780/b.jpg");
    assert_eq!(thumb["Images"][0]["Type"], "Thumb");
    assert_eq!(thumb["Images"][0]["Language"], "en");
    http.assert_sent(|r| r.url().contains("omdbapi.com") && r.url().contains("i=tt0078748"));
    Ok(())
}

#[laravel::test(app = tmdb_app)]
async fn a_provider_filter_skips_the_others_and_a_failing_provider_gives_none(app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with("tmdb.test/3/movie/348/images*", client::response().status(500))
        .with("omdbapi.com*", json!({ "Response": "False" }))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let movie = create!(Item { kind: "Movie", name: "Alien", sort_name: "alien", provider_ids: Some(LazyJson::from(BTreeMap::from([("Tmdb".to_owned(), "348".to_owned()), ("Imdb".to_owned(), "tt0078748".to_owned())]))) }).await?;
    let id = movie.id.simple().to_string();

    let only = app.get(format!("/Items/{id}/RemoteImages?providerName=themoviedb")).header("authorization", auth(&t)).await.assert_ok().json();
    assert_eq!(only, json!({ "Images": [], "TotalRecordCount": 0, "Providers": ["TheMovieDb", "The Open Movie Database"] }));
    http.assert_not_sent(|r| r.url().contains("omdbapi.com"));

    let failing = app.get(format!("/Items/{id}/RemoteImages")).header("authorization", auth(&t)).await.assert_ok().json();
    assert_eq!(failing["TotalRecordCount"], 0, "{failing}");
    http.assert_sent(|r| r.url().contains("omdbapi.com"));
    Ok(())
}

#[laravel::test(app = tmdb_app)]
async fn external_id_infos_follow_the_kind_of_item(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let series = create!(Item { kind: "Series", name: "Show", sort_name: "show" }).await?;
    let artist = create!(Item { kind: "MusicArtist", name: "Band", sort_name: "band" }).await?;
    let boxset = create!(Item { kind: "BoxSet", name: "Set", sort_name: "set" }).await?;

    let shown = app.get(format!("/Items/{}/ExternalIdInfos", series.id.simple())).header("authorization", auth(&t)).await.assert_ok().json();
    assert_eq!(keys(&shown), ["Imdb", "Tmdb", "Zap2It"], "{shown}");
    assert!(shown[0].get("Type").is_none(), "{shown}");
    assert_eq!(shown[1]["Type"], "Series", "{shown}");
    let shown = app.get(format!("/Items/{}/ExternalIdInfos", artist.id.simple())).header("authorization", auth(&t)).await.assert_ok().json();
    assert_eq!(keys(&shown), ["MusicBrainzArtist", "AudioDbArtist"], "{shown}");
    let shown = app.get(format!("/Items/{}/ExternalIdInfos", boxset.id.simple())).header("authorization", auth(&t)).await.assert_ok().json();
    assert_eq!(shown, json!([]));
    Ok(())
}

#[laravel::test(app = tmdb_app)]
async fn music_artist_providers_are_listed_for_any_user(app: Application) -> laravel::Result<()> {
    let viewer = User::factory().create().await?;
    let t = token(&app, &viewer).await;
    let artist = create!(Item { kind: "MusicArtist", name: "Band", sort_name: "band" }).await?;

    app.get(format!("/Items/{}/RemoteImages/Providers", artist.id.simple())).header("authorization", auth(&t)).await.assert_ok()
        .assert_json_path("", json!([{ "Name": "TheAudioDB", "SupportedImages": ["Primary", "Logo", "Banner", "Backdrop"] }]));
    app.get("/Items/00000000000000000000000000000000/RemoteImages/Providers").header("authorization", auth(&t)).await.assert_not_found();
    Ok(())
}
