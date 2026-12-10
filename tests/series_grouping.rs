use std::collections::BTreeMap;

use app::models::{Item, Library, User, LazyJson};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

/// A series with one season and one episode, both under the series' Tvdb id.
async fn show(library: &Library, tvdb: &str, season: i32, episode: &str) -> laravel::Result<Item> {
    let ids = BTreeMap::from([("Tvdb".to_string(), tvdb.to_string())]);
    let series = create!(Item { kind: "Series", name: "Show", sort_name: "Show", library_id: Some(library.id), provider_ids: Some(LazyJson::from(ids)) }).await?;
    let season_item = create!(Item { parent_id: series.id, series_id: series.id, kind: "Season", name: format!("Season {season}"), sort_name: format!("Season {season}"), index_number: season }).await?;
    create!(Item { parent_id: season_item.id, series_id: series.id, kind: "Episode", name: episode, sort_name: episode, index_number: 1, parent_index_number: season }).await?;
    Ok(series)
}

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

async fn get(app: &Application, token: &str, url: &str) -> Value {
    app.get(url).header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_ok().json()
}

/// The `Name`s of a listing, sorted.
fn names(body: &Value) -> Vec<String> {
    let mut names: Vec<String> = body["Items"].as_array().unwrap().iter().map(|i| i["Name"].as_str().unwrap().to_owned()).collect();
    names.sort();
    names
}

#[laravel::test]
async fn grouped_series_share_seasons_and_episodes(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Shows", kind: "tvshows", paths: db::Json(vec!["/media/shows".into()]) }).await?;
    let a = show(&library, "81356", 1, "A1").await?;
    let b = show(&library, "81356", 2, "B1").await?;
    app::jellyfin::episode_order::rebuild(Item::kind.eq("Episode")).await?;
    let token = token(&app, &user).await;

    let seasons = get(&app, &token, &format!("/Shows/{}/Seasons", a.id.simple())).await;
    assert_eq!(seasons["TotalRecordCount"], 2);
    assert_eq!(names(&seasons), ["Season 1", "Season 2"]);
    let episodes = get(&app, &token, &format!("/Shows/{}/Episodes", a.id.simple())).await;
    assert_eq!(names(&episodes), ["A1", "B1"]);
    let by_number = get(&app, &token, &format!("/Shows/{}/Episodes?season=2", a.id.simple())).await;
    assert_eq!(names(&by_number), ["B1"]);
    let from_b = get(&app, &token, &format!("/Shows/{}/Episodes", b.id.simple())).await;
    assert_eq!(names(&from_b), ["A1", "B1"]);
    Ok(())
}

#[laravel::test]
async fn grouping_off_keeps_each_series_alone(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Shows", kind: "tvshows", paths: db::Json(vec!["/media/shows".into()]), options: Some(json!({ "EnableAutomaticSeriesGrouping": false })) }).await?;
    let a = show(&library, "81356", 1, "A1").await?;
    show(&library, "81356", 2, "B1").await?;
    app::jellyfin::episode_order::rebuild(Item::kind.eq("Episode")).await?;
    let token = token(&app, &user).await;

    let episodes = get(&app, &token, &format!("/Shows/{}/Episodes", a.id.simple())).await;
    assert_eq!(names(&episodes), ["A1"]);
    Ok(())
}

#[laravel::test]
async fn grouping_never_crosses_libraries(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let first = create!(Library { name: "Shows", kind: "tvshows", paths: db::Json(vec!["/media/shows".into()]) }).await?;
    let second = create!(Library { name: "Shows 2", kind: "tvshows", paths: db::Json(vec!["/media/shows2".into()]) }).await?;
    let a = show(&first, "81356", 1, "A1").await?;
    show(&second, "81356", 2, "C1").await?;
    app::jellyfin::episode_order::rebuild(Item::kind.eq("Episode")).await?;
    let token = token(&app, &user).await;

    let episodes = get(&app, &token, &format!("/Shows/{}/Episodes", a.id.simple())).await;
    assert_eq!(names(&episodes), ["A1"]);
    Ok(())
}

#[laravel::test]
async fn a_hidden_series_stays_out_of_the_group(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    let library = create!(Library { name: "Shows", kind: "tvshows", paths: db::Json(vec!["/media/shows".into()]) }).await?;
    let a = show(&library, "81356", 1, "A1").await?;
    let mut b = show(&library, "81356", 2, "B1").await?;
    laravel::model::update!(b { tags: Some(LazyJson::from(vec!["adult".into()])) }).await?;
    let policy = app::models::UserPolicy { blocked_tags: vec!["adult".into()], ..Default::default() };
    laravel::model::update!(user { policy: Some(app::models::LazyJson::from(policy)) }).await?;
    app::jellyfin::episode_order::rebuild(Item::kind.eq("Episode")).await?;
    let token = token(&app, &user).await;

    assert_eq!(names(&get(&app, &token, &format!("/Shows/{}/Seasons", a.id.simple())).await), ["Season 1"]);
    assert_eq!(names(&get(&app, &token, &format!("/Shows/{}/Episodes", a.id.simple())).await), ["A1"]);
    Ok(())
}
