use std::path::PathBuf;

use app::models::{Item, Library, User};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// A 1x1 PNG, as jellyfin-web sends pictures: base64.
const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

/// A media root of the test's own.
fn app_for(name: &str) -> Application {
    let root = root_of(name);
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap())]).create()
}

fn root_of(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("local-metadata-{name}-{}", std::process::id()))
}

fn edit_app() -> Application {
    app_for("edit")
}

fn off_app() -> Application {
    app_for("off")
}

fn image_app() -> Application {
    app_for("image")
}

fn destroy_app() -> Application {
    app_for("destroy")
}

fn readonly_app() -> Application {
    app_for("readonly")
}

fn shows_app() -> Application {
    app_for("shows")
}

async fn admin_token(app: &Application) -> String {
    create!(User { name: "root", password: "password", is_admin: true }).await.unwrap();
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": "root", "Pw": "password" })).await;
    format!("MediaBrowser Token=\"{}\"", login.json()["AccessToken"].as_str().unwrap())
}

#[laravel::test(app = edit_app)]
async fn an_edit_writes_the_nfo_beside_the_movie_when_the_library_saves_local_metadata(app: Application) -> laravel::Result<()> {
    let auth = admin_token(&app).await;
    let library = create!(Library { name: "Films", kind: "movies", paths: db::Json(vec!["movies".into()]), options: Some(json!({ "SaveLocalMetadata": true })) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Alien", sort_name: "alien", path: "movies/Alien (1979)/alien.mkv" }).await?;
    let dir = root_of("edit").join("movies/Alien (1979)");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("alien.mkv"), b"x").unwrap();

    app.post(format!("/Items/{}", movie.id.simple())).header("authorization", &auth).json(json!({ "Name": "Alien", "Overview": "In space." })).await.assert_no_content();

    let nfo = std::fs::read_to_string(dir.join("alien.nfo")).unwrap();
    assert!(nfo.contains("<title>Alien</title>") && nfo.contains("<plot>In space.</plot>"), "{nfo}");
    Ok(())
}

#[laravel::test(app = off_app)]
async fn nothing_is_written_when_the_library_does_not_save_local_metadata(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let auth = admin_token(&app).await;
    let library = create!(Library { name: "Off", kind: "movies", paths: db::Json(vec!["off".into()]), options: Some(json!({ "SaveLocalMetadata": false })) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Alien", sort_name: "alien", path: "off/Alien (1979)/alien.mkv" }).await?;
    let dir = root_of("off").join("off/Alien (1979)");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("alien.mkv"), b"x").unwrap();

    app.post(format!("/Items/{}", movie.id.simple())).header("authorization", &auth).json(json!({ "Name": "Alien", "Overview": "In space." })).await.assert_no_content();
    app.post(format!("/Items/{}/Images/Primary", movie.id.simple())).header("authorization", &auth).body(PNG).await.assert_no_content();

    let written: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(written, ["alien.mkv"]);
    Ok(())
}

#[laravel::test(app = image_app)]
async fn an_uploaded_primary_image_is_saved_as_the_poster_beside_the_movie(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let auth = admin_token(&app).await;
    let library = create!(Library { name: "Films", kind: "movies", paths: db::Json(vec!["posters".into()]), options: Some(json!({ "SaveLocalMetadata": true })) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Alien", sort_name: "alien", path: "posters/Alien (1979)/alien.mkv" }).await?;
    let dir = root_of("image").join("posters/Alien (1979)");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("alien.mkv"), b"x").unwrap();

    app.post(format!("/Items/{}/Images/Primary", movie.id.simple())).header("authorization", &auth).body(PNG).await.assert_no_content();

    assert_eq!(std::fs::read(dir.join("poster.png")).unwrap(), base64_decode(PNG));
    Ok(())
}

#[laravel::test(app = shows_app)]
async fn a_series_writes_its_nfo_and_the_names_of_its_season_and_episode_pictures(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let auth = admin_token(&app).await;
    let library = create!(Library { name: "Shows", kind: "tvshows", paths: db::Json(vec!["shows".into()]), options: Some(json!({ "SaveLocalMetadata": true })) }).await?;
    let series = create!(Item { library_id: library.id, kind: "Series", name: "Show", sort_name: "show", path: "shows/Show (2020)" }).await?;
    let season = create!(Item { library_id: library.id, kind: "Season", name: "Season 1", sort_name: "season 1", parent_id: Some(series.id), series_id: Some(series.id), index_number: Some(1) }).await?;
    let episode = create!(Item { library_id: library.id, kind: "Episode", name: "Pilot", sort_name: "pilot", parent_id: Some(season.id), series_id: Some(series.id), path: "shows/Show (2020)/Season 01/s01e01.mkv", index_number: Some(1), parent_index_number: Some(1) }).await?;
    let root = root_of("shows");
    std::fs::create_dir_all(root.join("shows/Show (2020)/Season 01")).unwrap();
    std::fs::write(root.join("shows/Show (2020)/Season 01/s01e01.mkv"), b"x").unwrap();

    app.post(format!("/Items/{}", series.id.simple())).header("authorization", &auth).json(json!({ "Name": "Show", "Overview": "Two & more." })).await.assert_no_content();
    app.post(format!("/Items/{}/Images/Primary", series.id.simple())).header("authorization", &auth).body(PNG).await.assert_no_content();
    app.post(format!("/Items/{}/Images/Primary", season.id.simple())).header("authorization", &auth).body(PNG).await.assert_no_content();
    app.post(format!("/Items/{}/Images/Primary", episode.id.simple())).header("authorization", &auth).body(PNG).await.assert_no_content();

    let tvshow = std::fs::read_to_string(root.join("shows/Show (2020)/tvshow.nfo")).unwrap();
    assert!(tvshow.contains("<tvshow>") && tvshow.contains("<plot>Two &amp; more.</plot>"), "{tvshow}");
    assert!(root.join("shows/Show (2020)/poster.png").exists());
    assert!(root.join("shows/Show (2020)/season01-poster.png").exists());
    assert!(root.join("shows/Show (2020)/Season 01/s01e01-thumb.png").exists());
    Ok(())
}

#[laravel::test(app = destroy_app)]
async fn a_deleted_upload_takes_its_picture_beside_the_movie(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let auth = admin_token(&app).await;
    let library = create!(Library { name: "Films", kind: "movies", paths: db::Json(vec!["gone".into()]), options: Some(json!({ "SaveLocalMetadata": true })) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Alien", sort_name: "alien", path: "gone/Alien (1979)/alien.mkv" }).await?;
    let dir = root_of("destroy").join("gone/Alien (1979)");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("alien.mkv"), b"x").unwrap();
    app.post(format!("/Items/{}/Images/Primary", movie.id.simple())).header("authorization", &auth).body(PNG).await.assert_no_content();
    assert!(dir.join("poster.png").exists());

    app.delete(format!("/Items/{}/Images/Primary", movie.id.simple())).header("authorization", &auth).await.assert_no_content();

    assert!(!dir.join("poster.png").exists());
    Ok(())
}

#[laravel::test(app = readonly_app)]
async fn a_read_only_folder_does_not_fail_the_edit(app: Application) -> laravel::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let auth = admin_token(&app).await;
    let library = create!(Library { name: "Films", kind: "movies", paths: db::Json(vec!["locked".into()]), options: Some(json!({ "SaveLocalMetadata": true })) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Alien", sort_name: "alien", path: "locked/Alien (1979)/alien.mkv" }).await?;
    let dir = root_of("readonly").join("locked/Alien (1979)");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("alien.mkv"), b"x").unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();

    let answer = app.post(format!("/Items/{}", movie.id.simple())).header("authorization", &auth).json(json!({ "Name": "Alien", "Overview": "In space." })).await;
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();

    answer.assert_no_content();
    assert!(!dir.join("alien.nfo").exists());
    Ok(())
}

fn base64_decode(text: &str) -> Vec<u8> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(text).unwrap()
}

#[laravel::test(app = image_app)]
async fn an_indexed_image_upload_replaces_that_image(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let auth = admin_token(&app).await;
    let movie = create!(Item { kind: "Movie", name: "Alien", sort_name: "alien" }).await?;
    let id = movie.id.simple().to_string();

    app.post(format!("/Items/{id}/Images/Backdrop")).header("authorization", &auth).body(PNG).await.assert_no_content();
    app.post(format!("/Items/{id}/Images/Backdrop")).header("authorization", &auth).body(PNG).await.assert_no_content();
    app.post(format!("/Items/{id}/Images/Backdrop/0")).header("authorization", &auth).body(PNG).await.assert_no_content();
    let backdrops = |shown: serde_json::Value| shown.as_array().unwrap().iter().filter(|i| i["ImageType"] == "Backdrop").count();
    let shown = app.get(format!("/Items/{id}/Images")).header("authorization", &auth).await.assert_ok().json();
    assert_eq!(backdrops(shown), 2);
    app.post(format!("/Items/{id}/Images/Backdrop/2")).header("authorization", &auth).body(PNG).await.assert_no_content();
    let shown = app.get(format!("/Items/{id}/Images")).header("authorization", &auth).await.assert_ok().json();
    assert_eq!(backdrops(shown), 3);
    Ok(())
}
