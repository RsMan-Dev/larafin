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
    let movie = Item::query().filter(Item::kind.eq("Movie") & Item::name.eq("Alien (1979)")).first_or_fail().await?;
    assert_eq!((movie.name.as_str(), movie.year), ("Alien (1979)", Some(1979)));

    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.added, 1);
    let series = Item::query().filter(Item::kind.eq("Series")).first_or_fail().await?;
    assert_eq!(series.name, "Show");
    let season = Item::query().filter(Item::kind.eq("Season")).first_or_fail().await?;
    assert_eq!(season.index_number, Some(1));
    let episode = Item::query().filter(Item::kind.eq("Episode")).first_or_fail().await?;
    assert_eq!((episode.name.as_str(), episode.index_number), ("Show - S01E02 - Pilot", Some(2)));

    assert_eq!(scan(&films, "/nonexistent/ffprobe").await?.added, 0);
    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.added, 0);

    // A season poster added then removed on disk shows on the next rescans, as Jellyfin's.
    let kinds = || async { Item::query().filter(Item::kind.eq("Season")).first_or_fail().await.map(|s| s.images.map(|j| j.iter().map(|i| i.kind.clone()).collect::<Vec<_>>())) };
    std::fs::write(root().join("tv/Show/season01-poster.jpg"), b"")?;
    scan(&shows, "/nonexistent/ffprobe").await?;
    assert_eq!(kinds().await?, Some(vec!["Primary".to_owned()]));
    std::fs::remove_file(root().join("tv/Show/season01-poster.jpg"))?;
    scan(&shows, "/nonexistent/ffprobe").await?;
    assert_eq!(kinds().await?, None);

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

fn music_root() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("scan-music-{}", std::process::id()))
}

/// Builds the app on a fresh music folder: one album with two tracks and its cover. Its own folder, so the tests run apart.
fn music_app() -> Application {
    let root = music_root();
    let _ = std::fs::remove_dir_all(&root);
    for file in ["music/Daft Punk/Discovery/01 - One More Time.mp3", "music/Daft Punk/Discovery/02 - Aerodynamic.mp3", "music/Daft Punk/Discovery/cover.jpg"] {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), b"").unwrap();
    }
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap()), ("FFPROBE", "/nonexistent/ffprobe")]).create()
}

#[laravel::test(app = music_app)]
async fn scans_music_into_artists_albums_and_tracks(_app: Application) -> laravel::Result<()> {
    let music = create!(Library { name: "Music", kind: "music", paths: db::Json(vec!["music".to_owned()]) }).await?;

    assert_eq!(scan(&music, "/nonexistent/ffprobe").await?.added, 2);
    let artist = Item::query().filter(Item::kind.eq("MusicArtist")).first_or_fail().await?;
    assert_eq!(artist.name, "Daft Punk");
    let album = Item::query().filter(Item::kind.eq("MusicAlbum")).first_or_fail().await?;
    assert_eq!((album.name.as_str(), album.parent_id), ("Discovery", Some(artist.id)));
    let mut tracks = Item::query().filter(Item::kind.eq("Audio")).get().await?;
    tracks.sort_by_key(|t| t.index_number);
    assert_eq!(tracks.iter().map(|t| (t.parent_id, t.index_number, t.name.as_str())).collect::<Vec<_>>(), [(Some(album.id), Some(1), "One More Time"), (Some(album.id), Some(2), "Aerodynamic")]);

    assert_eq!(scan(&music, "/nonexistent/ffprobe").await?.added, 0);

    std::fs::remove_file(music_root().join("music/Daft Punk/Discovery/01 - One More Time.mp3"))?;
    std::fs::remove_file(music_root().join("music/Daft Punk/Discovery/02 - Aerodynamic.mp3"))?;
    assert_eq!(scan(&music, "/nonexistent/ffprobe").await?.removed, 2);
    assert_eq!(Item::query().filter(Item::kind.eq("MusicAlbum")).get().await?.len(), 0);
    assert_eq!(Item::query().filter(Item::kind.eq("MusicArtist")).get().await?.len(), 0);

    std::fs::remove_dir_all(music_root())?;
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
    app.post("/Library/Refresh").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.command("queue:work --stop-when-empty").await.assert_exit_code(0);
    let log = app.get("/System/ActivityLog/Entries?startIndex=0&limit=50").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    // Jellyfin logs a task only when it fails.
    assert!(log["Items"].as_array().unwrap().iter().all(|e| !e["Type"].as_str().unwrap().starts_with("ScheduledTask")), "{log}");
    std::fs::remove_dir_all(queued_root())?;
    Ok(())
}
