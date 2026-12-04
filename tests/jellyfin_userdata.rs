use app::models::{Item, Library, User};
use laravel::model::create;
use laravel::testing::prelude::*;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

/// A movie in a library, with no user data yet.
async fn seed() -> laravel::Result<(User, Item)> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 5400 }).await?;
    Ok((user, movie))
}

#[laravel::test]
async fn a_favorite_is_set_listed_and_removed(app: Application) -> laravel::Result<()> {
    let (user, movie) = seed().await?;
    let token = token(&app, &user).await;
    app.post(format!("/user_favorite_items/{}", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("IsFavorite", true);
    app.get("/items?is_favorite=true&recursive=true").header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1);
    app.delete(format!("/user_favorite_items/{}", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("IsFavorite", false);
    Ok(())
}

#[laravel::test]
async fn a_played_item_counts_its_plays_and_can_be_unmarked(app: Application) -> laravel::Result<()> {
    let (user, movie) = seed().await?;
    let token = token(&app, &user).await;
    app.post(format!("/UserPlayedItems/{}", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Played", true)
        .assert_json_path("PlayCount", 1);
    app.delete(format!("/UserPlayedItems/{}", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Played", false);
    Ok(())
}
