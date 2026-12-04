use app::models::{Genre, Item, Library, Person, User, UserItem};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

/// A movie, and a series with a season and an episode, in one library; the user has started the movie.
async fn seed() -> laravel::Result<(User, Library, Item, Item, Item)> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 5400 }).await?;
    let series = create!(Item { library_id: library.id, kind: "Series", name: "Severance", sort_name: "Severance" }).await?;
    let season = create!(Item { library_id: library.id, parent_id: series.id, series_id: series.id, kind: "Season", name: "Season 1", sort_name: "Season 1", index_number: 1 }).await?;
    let episode = create!(Item { library_id: library.id, parent_id: season.id, series_id: series.id, kind: "Episode", name: "Good News", sort_name: "Good News", index_number: 1, parent_index_number: 1 }).await?;
    create!(UserItem { user_id: user.id, item_id: movie.id, position_seconds: 120 }).await?;
    Ok((user, library, movie, series, episode))
}

#[laravel::test]
async fn genres_and_similar_follow_the_shared_genre(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let drama = create!(Genre { name: "Drama" }).await?;
    let comedy = create!(Genre { name: "Comedy" }).await?;
    let first = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    let second = create!(Item { library_id: library.id, kind: "Movie", name: "Collateral", sort_name: "Collateral" }).await?;
    let third = create!(Item { library_id: library.id, kind: "Movie", name: "Hot Fuzz", sort_name: "Hot Fuzz" }).await?;
    first.genres().attach(&drama).await?;
    second.genres().attach(&drama).await?;
    third.genres().attach(&comedy).await?;
    let token = token(&app, &user).await;
    app.get("/Genres").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 2);
    app.get(format!("/Items/{}/Similar", first.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_count_at("Items", 1);
    Ok(())
}

#[laravel::test]
async fn search_hints_match_the_name_prefix(app: Application) -> laravel::Result<()> {
    let (user, ..) = seed().await?;
    let token = token(&app, &user).await;
    app.get("/Search/Hints?searchTerm=hea").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("SearchHints.0.Name", "Heat");
    app.get("/Search/Hints").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_status(400);
    Ok(())
}

#[laravel::test]
async fn search_term_matches_items_and_persons_through_the_search_index(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "Alien", sort_name: "Alien" }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat" }).await?;
    create!(Person { name: "Charlie Chaplin" }).await?;
    create!(Person { name: "Sigourney Weaver" }).await?;
    let token = token(&app, &user).await;
    app.get("/Items?SearchTerm=lie&Recursive=true").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1).assert_json_path("Items.0.Name", "Alien");
    app.get("/Persons?SearchTerm=lie").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1).assert_json_path("Items.0.Name", "Charlie Chaplin");
    Ok(())
}

#[laravel::test]
async fn filters_list_genres_and_theme_media_is_empty(app: Application) -> laravel::Result<()> {
    let (user, library, movie, ..) = seed().await?;
    let drama = create!(Genre { name: "Drama" }).await?;
    movie.genres().attach(&drama).await?;
    let token = token(&app, &user).await;
    app.get(format!("/Items/Filters?parentId={}", library.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Genres.0", "Drama");
    app.get(format!("/Items/{}/ThemeMedia", movie.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("ThemeVideosResult.TotalRecordCount", 0);
    app.get("/Items/Counts").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("MovieCount", 1).assert_json_path("SeriesCount", 1);
    for path in ["/Channels", "/LiveTv/Channels"] {
        app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    }
    Ok(())
}

#[laravel::test]
async fn studios_are_aggregated_and_filter_items(app: Application) -> laravel::Result<()> {
    let (user, _, mut movie, mut series, _) = seed().await?;
    update!(movie { studios: db::Json(vec!["Warner Bros.".to_owned()]) }).await?;
    update!(series { studios: db::Json(vec!["Apple TV+".to_owned(), "Warner Bros.".to_owned()]) }).await?;
    let token = token(&app, &user).await;
    let studios = app.get("/Studios").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await;
    studios.assert_json_path("TotalRecordCount", 2).assert_json_path("Items.1.Name", "Warner Bros.");
    let warner = studios.json()["Items"][1]["Id"].as_str().unwrap().to_owned();
    app.get(format!("/Items?StudioIds={warner}&Recursive=true")).header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await.assert_json_path("TotalRecordCount", 2);
    app.get("/Items?Studios=Apple%20TV%2B&Fields=Studios&Recursive=true").header("authorization", format!("MediaBrowser Token=\"{}\"", &token)).await
        .assert_json_path("TotalRecordCount", 1)
        .assert_json_path("Items.0.Studios.0.Id", studios.json()["Items"][0]["Id"].clone());
    Ok(())
}
