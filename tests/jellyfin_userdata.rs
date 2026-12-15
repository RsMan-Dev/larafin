use app::models::{Genre, Item, Library, Person, User, LazyJson};
use laravel::model::{create, update};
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
    app.get("/items?is_favorite=true&recursive=true").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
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

#[laravel::test]
async fn a_person_favorite_is_set_listed_and_removed_under_its_plain_key(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let amelie = create!(Person { name: "Amélie" }).await?;
    let token = token(&app, &user).await;
    let id = amelie.id.simple();
    app.post(format!("/user_favorite_items/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("IsFavorite", true)
        .assert_json_path("Key", "Person-Amelie");
    app.get("/persons?isFavorite=true").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.UserData.IsFavorite", true);
    app.delete(format!("/user_favorite_items/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("IsFavorite", false);
    app.get("/persons?isFavorite=true").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 0);
    Ok(())
}

#[laravel::test]
async fn a_studio_and_a_genre_favorite_are_listed_and_removed(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let mut movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    update!(movie { studios: LazyJson::from(vec!["Warner Bros.".to_owned()]) }).await?;
    movie.genres().attach(&create!(Genre { name: "Drama" }).await?).await?;
    let token = token(&app, &user).await;
    let auth = format!("MediaBrowser Token=\"{}\"", token);
    let studio = app.get("/Studios").header("authorization", auth.clone()).await.json()["Items"][0]["Id"].as_str().unwrap().to_owned();
    let genre = app.get("/Genres").header("authorization", auth.clone()).await.json()["Items"][0]["Id"].as_str().unwrap().to_owned();
    for (list, id) in [("/Studios", studio), ("/Genres", genre)] {
        app.post(format!("/user_favorite_items/{id}")).header("authorization", auth.clone()).await.assert_ok()
            .assert_json_path("IsFavorite", true);
        app.get(format!("{list}?isFavorite=true")).header("authorization", auth.clone()).await.assert_ok()
            .assert_json_path("TotalRecordCount", 1);
        app.delete(format!("/user_favorite_items/{id}")).header("authorization", auth.clone()).await.assert_ok()
            .assert_json_path("IsFavorite", false);
        app.get(format!("{list}?isFavorite=true")).header("authorization", auth.clone()).await.assert_ok()
            .assert_json_path("TotalRecordCount", 0);
    }
    Ok(())
}

#[laravel::test]
async fn an_unknown_id_has_no_favorite(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    app.post("/user_favorite_items/00000000000000000000000000000001").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn a_rating_is_a_number_out_of_ten_and_likes_follow_it(app: Application) -> laravel::Result<()> {
    let (user, movie) = seed().await?;
    let token = token(&app, &user).await;
    let auth = format!("MediaBrowser Token=\"{}\"", token);
    let data = format!("/UserItems/{}/UserData", movie.id.simple());
    let rating = format!("/UserItems/{}/Rating", movie.id.simple());
    app.post(&data).header("authorization", &auth).json(serde_json::json!({ "Rating": 7 })).await.assert_ok()
        .assert_json_path("Rating", 7.0)
        .assert_json_path("Likes", true);
    app.post(format!("{rating}?likes=false")).header("authorization", &auth).await.assert_ok()
        .assert_json_path("Rating", 1.0)
        .assert_json_path("Likes", false);
    app.post(&data).header("authorization", &auth).json(serde_json::json!({ "Rating": 12 })).await.assert_status(400);
    let cleared = app.delete(&rating).header("authorization", &auth).await.assert_ok().json();
    assert!(cleared["Rating"].is_null());
    assert!(cleared.get("Likes").is_none());
    Ok(())
}

#[laravel::test]
async fn a_played_mark_takes_the_date_and_counts_a_dated_play(app: Application) -> laravel::Result<()> {
    let (mut user, movie) = seed().await?;
    update!(user { policy: Some(app::models::UserPolicy { enable_user_preference_access: false, ..Default::default() }) }).await?;
    let token = token(&app, &user).await;
    let auth = format!("MediaBrowser Token=\"{}\"", token);
    app.post(format!("/UserPlayedItems/{}", movie.id.simple())).header("authorization", auth.clone()).await.assert_ok()
        .assert_json_path("PlayCount", 1);
    app.post(format!("/UserPlayedItems/{}?datePlayed=2026-01-02T03:04:05", movie.id.simple())).header("authorization", auth).await.assert_ok()
        .assert_json_path("PlayCount", 2)
        .assert_json_path_where::<String>("LastPlayedDate", |d| d.starts_with("2026-01-02T03:04:05"));
    Ok(())
}
