use app::models::{Item, Library, User, LazyJson};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

/// A compilation: two tracks by A and B on an album whose own artist is Various Artists.
#[laravel::test]
async fn track_artists_list_apart_from_the_album_artist(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let library = create!(Library { name: "Music", kind: "music", paths: db::Json(vec!["/media/music".into()]) }).await?;
    let various = create!(Item { library_id: library.id, kind: "MusicArtist", name: "Various Artists", sort_name: "various artists" }).await?;
    let album = create!(Item { library_id: library.id, kind: "MusicAlbum", parent_id: various.id, name: "Compilation Test", sort_name: "compilation test", artists: Some(LazyJson::from(vec!["A".into(), "B".into()])), album_artist_list: Some(LazyJson::from(vec!["Various Artists".into()])) }).await?;
    for (number, name) in [(1, "A"), (2, "B")] {
        create!(Item { library_id: library.id, kind: "MusicArtist", name: name, sort_name: name.to_lowercase() }).await?;
        create!(Item { library_id: library.id, kind: "Audio", parent_id: album.id, name: name, sort_name: name, index_number: number, artists: Some(LazyJson::from(vec![name.into()])) }).await?;
    }
    let token = token(&app, &user).await;
    app.get("/Artists").header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_ok()
        .assert_json_path("TotalRecordCount", 2).assert_json_path("Items.0.Name", "A").assert_json_path("Items.1.Name", "B");
    app.get("/Artists/AlbumArtists").header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_ok()
        .assert_json_path("TotalRecordCount", 1).assert_json_path("Items.0.Name", "Various Artists");
    app.get(format!("/Items/{}", album.id.simple())).header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_ok()
        .assert_json_path("Artists.0", "A").assert_json_path("Artists.1", "B").assert_json_path("AlbumArtist", "Various Artists");
    Ok(())
}
