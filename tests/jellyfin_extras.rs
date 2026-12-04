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
    get("/Years/1995".into()).await.assert_ok().assert_json_path("Type", "Year");
    // Jellyfin's ids and placeholder fields for a year.
    get("/Years/1966".into()).await.assert_not_found();
    let year = get("/Years?SortBy=SortName".into()).await.json()["Items"][0].clone();
    assert_eq!((year["MediaType"].as_str(), year["UserData"]["Key"].as_str(), year.get("IsFolder")), (Some("Unknown"), Some("Year-1995"), None));
    get("/Years/1800".into()).await.assert_not_found();
    let id = year["Id"].as_str().unwrap().to_owned();
    get(format!("/Items/{id}")).await.assert_ok().assert_json_path("Type", "Year").assert_json_path("Name", "1995");
    let ancestors = get(format!("/Items/{}/Ancestors", episode.id.simple())).await.assert_ok().json();
    let kinds: Vec<&str> = ancestors.as_array().unwrap().iter().map(|a| a["Type"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["Season", "Series", "CollectionFolder", "UserRootFolder"]);
    get("/GetUtcTime".into()).await.assert_ok();
    get(format!("/Movies/{}/Similar", series.id.simple())).await.assert_ok();

    app.post(format!("/UserItems/{}/Rating?likes=true", episode.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("Likes", true);
    app.post(format!("/PlayingItems/{}/Progress?positionTicks=6000000000", episode.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_no_content();
    let row = UserItem::first_where(UserItem::user_id.eq(user.id) & UserItem::item_id.eq(episode.id)).await?.unwrap();
    assert_eq!((row.position_seconds, row.likes), (600, Some(true)));
    Ok(())
}
