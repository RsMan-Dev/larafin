use app::models::{Item, Library, Stored, User, UserItem, LazyJson};
use laravel::model::{create, update};
use laravel::testing::prelude::*;

async fn header(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await;
    format!("MediaBrowser Token=\"{}\"", login.json()["AccessToken"].as_str().unwrap())
}

async fn library() -> laravel::Result<(User, Library, Item)> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 5400 }).await?;
    Ok((user, library, movie))
}

#[laravel::test]
async fn filters_list_tags_and_skip_unknown_years_and_empty_ratings(app: Application) -> laravel::Result<()> {
    let (user, _, mut movie) = library().await?;
    update!(movie { tags: Some(LazyJson::from(vec!["Noir".to_owned()])), year: 0, official_rating: "".to_owned() }).await?;
    let auth = header(&app, &user).await;
    let filters = app.get("/Items/Filters?Recursive=true").header("authorization", &auth).await;
    filters.assert_ok().assert_json_path("Tags.0", "Noir").assert_json_path("Years", serde_json::json!([])).assert_json_path("OfficialRatings", serde_json::json!([]));
    app.get("/Items/Filters2?Recursive=true").header("authorization", &auth).await.assert_json_path("Tags.0", "Noir")
        .assert_json_path("AudioLanguages", serde_json::json!([]));
    Ok(())
}

#[laravel::test]
async fn filters2_lists_the_years_and_official_ratings_of_the_matches(app: Application) -> laravel::Result<()> {
    let (user, library, mut movie) = library().await?;
    update!(movie { year: 1995, official_rating: "R".to_owned() }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "Ronin", sort_name: "Ronin", year: 1998, official_rating: "PG".to_owned() }).await?;
    let auth = header(&app, &user).await;
    app.get("/Items/Filters2?Recursive=true").header("authorization", &auth).await.assert_ok()
        .assert_json_path("Years", serde_json::json!([1995, 1998]))
        .assert_json_path("OfficialRatings", serde_json::json!(["PG", "R"]));
    Ok(())
}

#[laravel::test]
async fn suggestions_include_played_items_of_the_asked_type(app: Application) -> laravel::Result<()> {
    let (user, _, mut movie) = library().await?;
    let media = serde_json::json!({ "container": "mkv,webm", "streams": [{ "index": 0, "type": "Video", "codec": "h264" }] });
    update!(movie { path: Some("/media/films/Heat.mkv".to_owned()) }).await?;
    movie.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    create!(UserItem { user_id: user.id, item_id: movie.id, played: true, play_count: 1 }).await?;
    let auth = header(&app, &user).await;
    let movies = app.get("/Items/Suggestions?Type=Movie&Limit=5").header("authorization", &auth).await;
    movies.assert_ok().assert_json_path("Items.0.Name", "Heat");
    movies.assert_json_path("Items.0.MediaSources.0.Container", "mkv");
    app.get("/Items/Suggestions?Type=Episode").header("authorization", &auth).await.assert_json_path("Items", serde_json::json!([]));
    Ok(())
}

#[laravel::test]
async fn marking_played_twice_without_a_date_keeps_one_play(app: Application) -> laravel::Result<()> {
    let (user, _, movie) = library().await?;
    let auth = header(&app, &user).await;
    for _ in 0..2 {
        app.post(format!("/UserPlayedItems/{}", movie.id.simple())).header("authorization", &auth).await.assert_ok().assert_json_path("PlayCount", 1);
    }
    Ok(())
}

#[laravel::test]
async fn the_root_listing_hides_gated_fields_unless_asked(app: Application) -> laravel::Result<()> {
    let (user, ..) = library().await?;
    let auth = header(&app, &user).await;
    let plain = app.get("/Items").header("authorization", &auth).await;
    plain.assert_ok();
    assert!(plain.json()["Items"][0].get("CanDelete").is_none());
    assert!(plain.json()["Items"][0].get("ParentId").is_none());
    let asked = app.get("/Items?Fields=CanDelete").header("authorization", &auth).await;
    assert!(asked.json()["Items"][0].get("CanDelete").is_some());
    Ok(())
}
