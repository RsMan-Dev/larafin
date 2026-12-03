use app::models::{Item, Library, User};
use app::scan::scan;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

fn root() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("scan-{}", std::process::id()))
}

/// Builds the app on a fresh media folder holding one movie and one episode.
fn scan_app() -> Application {
    let root = root();
    let _ = std::fs::remove_dir_all(&root);
    for file in ["movies/Alien (1979)/Alien.mkv", "movies/Heat (1995)/Heat.mkv", "tv/Show/Season 1/Show - S01E02 - Pilot.mkv"] {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), b"").unwrap();
    }
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap()), ("FFPROBE", "/nonexistent/ffprobe")]).create()
}

#[laravel::test(app = scan_app)]
async fn scans_new_and_removed_files(_app: Application) -> laravel::Result<()> {
    let films = create!(Library { name: "Films", kind: "movies", paths: db::Json(vec!["movies".to_owned()]) }).await?;
    let shows = create!(Library { name: "Shows", kind: "tvshows", paths: db::Json(vec!["tv".to_owned()]) }).await?;

    assert_eq!(scan(&films, "/nonexistent/ffprobe").await?.added, 2);
    let movie = Item::query().filter(Item::kind.eq("Movie") & Item::name.eq("Alien")).first_or_fail().await?;
    assert_eq!((movie.name.as_str(), movie.year), ("Alien", Some(1979)));

    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.added, 1);
    let series = Item::query().filter(Item::kind.eq("Series")).first_or_fail().await?;
    assert_eq!(series.name, "Show");
    let season = Item::query().filter(Item::kind.eq("Season")).first_or_fail().await?;
    assert_eq!(season.index_number, Some(1));
    let episode = Item::query().filter(Item::kind.eq("Episode")).first_or_fail().await?;
    assert_eq!((episode.name.as_str(), episode.index_number), ("Pilot", Some(2)));

    assert_eq!(scan(&films, "/nonexistent/ffprobe").await?.added, 0);
    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.added, 0);

    std::fs::remove_file(root().join("movies/Alien (1979)/Alien.mkv"))?;
    assert_eq!(scan(&films, "/nonexistent/ffprobe").await?.removed, 1);
    assert_eq!(Item::query().filter(Item::kind.eq("Movie")).get().await?.len(), 1);

    // An unmounted share: the folder exists but is empty, nothing is removed.
    std::fs::remove_dir_all(root().join("tv"))?;
    std::fs::create_dir_all(root().join("tv"))?;
    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.removed, 0);
    assert_eq!(Item::query().filter(Item::kind.eq("Episode")).get().await?.len(), 1);

    std::fs::remove_dir_all(root())?;
    Ok(())
}

fn queued_root() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("scan-queue-{}", std::process::id()))
}

/// A database queue, so `queue:work` runs the scan and fires its events; the sync driver fires none.
fn queued_app() -> Application {
    let root = queued_root();
    std::fs::create_dir_all(root.join("movies")).unwrap();
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap()), ("FFPROBE", "/nonexistent/ffprobe"), ("QUEUE_CONNECTION", "database")]).create()
}

#[laravel::test(app = queued_app)]
async fn a_library_refresh_logs_the_completed_scan(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    create!(Library { name: "Films", kind: "movies", paths: db::Json(vec!["movies".to_owned()]) }).await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": admin.name, "Pw": "password" })).await;
    let t = login.json()["AccessToken"].as_str().unwrap().to_owned();
    app.post("/Library/Refresh").header("x-emby-token", &t).await.assert_no_content();
    app.command("queue:work --stop-when-empty").await.assert_exit_code(0);
    let log = app.get("/System/ActivityLog/Entries?startIndex=0&limit=50").header("x-emby-token", &t).await.assert_ok().json();
    assert!(log["Items"].as_array().unwrap().iter().any(|e| e["Type"] == "ScheduledTaskCompleted"), "{log}");
    std::fs::remove_dir_all(queued_root())?;
    Ok(())
}
