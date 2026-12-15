use std::collections::BTreeMap;

use app::models::{Item, User, LazyJson};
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

#[laravel::test]
async fn the_editor_locks_an_item_and_its_children(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let auth = format!("MediaBrowser Token=\"{t}\"");
    let series = create!(Item { kind: "Series", name: "S", sort_name: "s" }).await?;
    let season = create!(Item { kind: "Season", name: "Saison 1", sort_name: "saison 1", parent_id: Some(series.id), series_id: Some(series.id), index_number: Some(1) }).await?;
    let episode = create!(Item { kind: "Episode", name: "E1", sort_name: "e1", parent_id: Some(season.id), series_id: Some(series.id) }).await?;
    create!(Item { kind: "Movie", name: "Alien", sort_name: "alien" }).await?;
    let id = series.id.simple().to_string();

    app.post(format!("/Items/{id}")).header("authorization", &auth).json(json!({ "Name": "S", "LockData": true, "LockedFields": ["Name", "Bogus"] })).await.assert_no_content();
    let shown = app.get(format!("/Items/{id}")).header("authorization", &auth).await.assert_ok().json();
    assert_eq!((&shown["LockData"], &shown["LockedFields"]), (&json!(true), &json!(["Name"])));
    let child = format!("/Items/{}", episode.id.simple());
    assert_eq!(app.get(&child).header("authorization", &auth).await.assert_ok().json()["LockData"], true);

    let locked = app.get("/Items?Recursive=true&IsLocked=true").header("authorization", &auth).await.assert_ok().json();
    let names: Vec<&str> = locked["Items"].as_array().unwrap().iter().filter_map(|i| i["Name"].as_str()).collect();
    assert!(names.contains(&"S") && !names.contains(&"Alien"), "{names:?}");

    app.post(format!("/Items/{id}")).header("authorization", &auth).json(json!({ "Name": "S", "LockData": false })).await.assert_no_content();
    assert_eq!(app.get(&child).header("authorization", &auth).await.assert_ok().json()["LockData"], false);
    Ok(())
}

#[laravel::test(app = tmdb_app)]
async fn a_locked_item_is_not_refreshed(app: Application) -> laravel::Result<()> {
    let http = client::fake()
        .with("tmdb.test/3/movie/348*", json!({ "id": 348, "title": "Alien (Director's Cut)", "release_date": "1979-05-25", "overview": "In space." }))
        .prevent_stray_requests();
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let auth = format!("MediaBrowser Token=\"{t}\"");
    let tmdb = || Some(LazyJson::from(BTreeMap::from([("Tmdb".to_owned(), "348".to_owned())])));
    let locked = create!(Item { kind: "Movie", name: "Locked", sort_name: "locked", provider_ids: tmdb(), lock_data: true }).await?;
    app.post(format!("/Items/{}/Refresh?ReplaceAllMetadata=true", locked.id.simple())).header("authorization", &auth).await.assert_no_content();
    http.assert_nothing_sent();

    let free = create!(Item { kind: "Movie", name: "Alien", sort_name: "alien", provider_ids: tmdb(), locked_fields: Some(LazyJson::from(vec!["Name".to_owned()])) }).await?;
    app.post(format!("/Items/{}/Refresh?ReplaceAllMetadata=true", free.id.simple())).header("authorization", &auth).await.assert_no_content();
    http.assert_sent(|r| r.url().contains("tmdb.test/3/movie/348"));
    let shown = app.get(format!("/Items/{}", free.id.simple())).header("authorization", &auth).await.assert_ok().json();
    assert_eq!((shown["Name"].as_str(), shown["Overview"].as_str()), (Some("Alien"), Some("In space.")));
    Ok(())
}

#[laravel::test]
async fn the_editor_keeps_the_first_spelling_of_a_genre(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    let movie = create!(Item { kind: "Movie", name: "Alien", sort_name: "alien" }).await?;
    let id = movie.id.simple().to_string();

    app.post(format!("/Items/{id}")).header("authorization", &auth).json(json!({ "Name": "Alien", "Genres": ["Horror", "horror", "Science Fiction"] })).await.assert_no_content();
    let shown = app.get(format!("/Items/{id}")).header("authorization", &auth).await.assert_ok().json();
    assert_eq!(shown["Genres"], json!(["Horror", "Science Fiction"]), "{shown}");
    Ok(())
}

#[laravel::test]
async fn the_editor_replaces_the_people(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);
    let movie = create!(Item { kind: "Movie", name: "Alien", sort_name: "alien" }).await?;
    let id = movie.id.simple().to_string();
    let people = |list: serde_json::Value| app.post(format!("/Items/{id}")).header("authorization", &auth).json(json!({ "Name": "Alien", "People": list }));

    people(json!([{ "Name": "Sigourney Weaver", "Role": "Ripley", "Type": "Actor" }, { "Name": "Ridley Scott", "Type": "director" }, { "Name": " " }])).await.assert_no_content();
    let shown = app.get(format!("/Items/{id}")).header("authorization", &auth).await.assert_ok().json();
    let cast: Vec<(String, String)> = shown["People"].as_array().unwrap().iter().map(|p| (p["Name"].as_str().unwrap().to_owned(), p["Type"].as_str().unwrap().to_owned())).collect();
    assert_eq!(cast, vec![("Sigourney Weaver".to_owned(), "Actor".to_owned()), ("Ridley Scott".to_owned(), "Director".to_owned())]);
    assert_eq!(shown["People"][0]["Role"], "Ripley");

    people(json!([{ "Name": "Ian Holm", "Type": "Actor" }])).await.assert_no_content();
    let shown = app.get(format!("/Items/{id}")).header("authorization", &auth).await.assert_ok().json();
    assert_eq!(shown["People"].as_array().unwrap().len(), 1);
    assert_eq!(shown["People"][0]["Name"], "Ian Holm");

    // No People key leaves them as they are.
    app.post(format!("/Items/{id}")).header("authorization", &auth).json(json!({ "Name": "Alien" })).await.assert_no_content();
    assert_eq!(app.get(format!("/Items/{id}")).header("authorization", &auth).await.assert_ok().json()["People"].as_array().unwrap().len(), 1);
    Ok(())
}
