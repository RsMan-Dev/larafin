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
async fn reads_follow_jellyfin_12_4(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "heat", year: 1995 }).await?;
    create!(Item { library_id: library.id, kind: "Trailer", name: "Heat teaser", sort_name: "heat teaser", year: 1995 }).await?;
    let series = create!(Item { library_id: library.id, kind: "Series", name: "Severance", sort_name: "severance", year: 2022 }).await?;
    let season = create!(Item { library_id: library.id, parent_id: series.id, series_id: series.id, kind: "Season", name: "Season 1", sort_name: "season 1", index_number: 1 }).await?;
    create!(Item { library_id: library.id, parent_id: season.id, series_id: series.id, kind: "Episode", name: "Good News", sort_name: "good news" }).await?;
    let token = token(&app, &user).await;
    let get = |path: String| app.get(path).header("authorization", format!("MediaBrowser Token=\"{}\"", token));

    // A series has no media sources: Jellyfin 12.4 answers 400, 10.11 crashed with a 500.
    get(format!("/Items/{}/PlaybackInfo", series.id.simple())).await.assert_status(400);
    // /Trailers lists the trailers (Jellyfin's own controller crashes on a missing user).
    get("/Trailers?Recursive=true".into()).await.assert_ok().assert_json_path("TotalRecordCount", 1).assert_json_path("Items.0.Type", "Trailer");
    // Any name is a genre, music genre or studio, as Jellyfin makes one when asked.
    get("/Genres/Nothing".into()).await.assert_ok().assert_json_path("Type", "Genre").assert_json_path("ChildCount", 0).assert_json_path("PlayAccess", "Full");
    get("/MusicGenres/Nothing".into()).await.assert_ok().assert_json_path("Type", "MusicGenre");
    get("/Studios/Nobody".into()).await.assert_ok().assert_json_path("Type", "Studio").assert_json_path("MovieCount", 0);
    get("/MusicGenres/Nothing/InstantMix".into()).await.assert_ok().assert_json_path("TotalRecordCount", 0);
    // A series dates its newest episode; views and seasons keep Jellyfin's never-set date.
    let never = "0001-01-01T00:00:00.0000000Z";
    let added = get(format!("/Items/{}", series.id.simple())).await.assert_ok().json()["DateLastMediaAdded"].clone();
    assert!(added.as_str().is_some_and(|d| d != never), "{added}");
    get(format!("/Items/{}", season.id.simple())).await.assert_ok().assert_json_path("DateLastMediaAdded", never);
    get("/UserViews".into()).await.assert_ok().assert_json_path("Items.0.DateLastMediaAdded", never);
    // Counts cover every visible type, trailers and the library folder included, and isFavorite.
    get("/Items/Counts".into()).await.assert_ok().assert_json_path("MovieCount", 1).assert_json_path("TrailerCount", 1).assert_json_path("ItemCount", 6);
    create!(UserItem { user_id: user.id, item_id: movie.id, is_favorite: true }).await?;
    get("/Items/Counts?isFavorite=true".into()).await.assert_ok().assert_json_path("ItemCount", 1);
    get("/Items/Counts?isFavorite=false".into()).await.assert_ok().assert_json_path("ItemCount", 5).assert_json_path("MovieCount", 0);
    // Search hints leave out what is null, and IsFolder unless true.
    let hint = get("/Search/Hints?searchTerm=heat".into()).await.assert_ok().json()["SearchHints"][0].clone();
    assert_eq!((hint.get("IsFolder"), hint.get("IndexNumber"), hint.get("ChannelId")), (None, None, Some(&serde_json::Value::Null)));
    Ok(())
}
