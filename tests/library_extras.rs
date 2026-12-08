use std::path::PathBuf;

use app::jobs::ScanLibrary;
use app::jellyfin::task_work::execute;
use app::models::{Item, Library, Stored, User};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::json;

const DAY: i64 = 86_400;

/// A media root of the test's own, with a fake ffmpeg writing a JPEG to its last argument.
fn app_for(name: &str) -> Application {
    let root = root_of(name);
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let ffmpeg = root.join("ffmpeg.sh");
    std::fs::write(&ffmpeg, "#!/bin/sh\nfor last; do :; done\nprintf jpg > \"$last\"\n").unwrap();
    std::fs::set_permissions(&ffmpeg, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    app::testing::configure()
        .with_envs([("MEDIA_ROOT", root.to_str().unwrap()), ("FFPROBE", "/nonexistent/ffprobe"), ("FFMPEG", ffmpeg.to_str().unwrap())])
        .create()
}

fn root_of(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("library-extras-{name}-{}", std::process::id()))
}

fn chapters_app() -> Application {
    app_for("chapters")
}

fn lyrics_app() -> Application {
    app_for("lyrics")
}

fn scan_app() -> Application {
    app_for("scan")
}

async fn admin_token(app: &Application) -> String {
    create!(User { name: "root", password: "password", is_admin: true }).await.unwrap();
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": "root", "Pw": "password" })).await;
    format!("MediaBrowser Token=\"{}\"", login.json()["AccessToken"].as_str().unwrap())
}

/// A video of 60 s with two chapters, the second one at 30 s.
async fn clip(library: &Library, name: &str, path: &str) -> laravel::Result<Item> {
    let mut item = create!(Item { library_id: library.id, kind: "Movie", name: name, sort_name: name, path: path, runtime_seconds: 60 }).await?;
    item.save_media(serde_json::from_value::<Stored>(json!({ "streams": [{ "index": 0, "type": "Video" }], "chapters": [{ "start_seconds": 0.0, "name": "Intro" }, { "start_seconds": 30.0, "name": "Main" }] })).unwrap()).await?;
    Ok(item)
}

#[laravel::test(app = chapters_app)]
async fn chapter_images_are_extracted_when_the_library_enables_them(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let auth = admin_token(&app).await;
    let on = create!(Library { name: "On", kind: "movies", paths: db::Json(vec!["".into()]), options: Some(json!({ "EnableChapterImageExtraction": true })) }).await?;
    let off = create!(Library { name: "Off", kind: "movies", paths: db::Json(vec!["".into()]) }).await?;
    let (video, other) = (clip(&on, "Clip", "clip.mkv").await?, clip(&off, "Other", "other.mkv").await?);

    execute("RefreshChapterImages").await?;

    let disk = laravel::storage::disk("local")?;
    assert!(disk.exists(&format!("chapters/{}/0.jpg", video.id.simple())).await?);
    assert!(disk.exists(&format!("chapters/{}/1.jpg", video.id.simple())).await?);
    assert!(!disk.exists(&format!("chapters/{}/0.jpg", other.id.simple())).await?);

    let shown = app.get(format!("/Items/{}?Fields=Chapters", video.id.simple())).header("authorization", &auth).await.assert_ok().json();
    assert!(shown["Chapters"][0]["ImageTag"].is_string(), "{shown}");
    assert_ne!(shown["Chapters"][0]["ImageDateModified"], "0001-01-01T00:00:00.0000000Z", "{shown}");
    app.get(format!("/Items/{}/Images/Chapter/1", video.id.simple())).await.assert_ok();

    let other_shown = app.get(format!("/Items/{}?Fields=Chapters", other.id.simple())).header("authorization", &auth).await.assert_ok().json();
    assert!(other_shown["Chapters"][0].get("ImageTag").is_none(), "{other_shown}");
    app.get(format!("/Items/{}/Images/Chapter/1", other.id.simple())).await.assert_status(404);
    Ok(())
}

#[laravel::test(app = lyrics_app)]
async fn lyrics_go_beside_the_track_when_the_library_saves_them_with_media(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let auth = admin_token(&app).await;
    let library = create!(Library { name: "Music", kind: "music", paths: db::Json(vec!["music".into()]), options: Some(json!({ "SaveLyricsWithMedia": true })) }).await?;
    let track = create!(Item { library_id: library.id, kind: "Audio", name: "One", sort_name: "one", path: "music/Album/1.flac" }).await?;
    let root = root_of("lyrics");
    std::fs::create_dir_all(root.join("music/Album")).unwrap();
    std::fs::write(root.join("music/Album/1.flac"), b"x").unwrap();

    app.post(format!("/Audio/{}/Lyrics?fileName=x.lrc", track.id.simple())).header("authorization", &auth).body("[00:12.50]Hello").await.assert_ok();

    assert_eq!(std::fs::read_to_string(root.join("music/Album/1.lrc")).unwrap(), "[00:12.50]Hello");
    assert!(!laravel::storage::disk("local")?.exists(&format!("lyrics/{}.lrc", track.id.simple())).await?);
    app.delete(format!("/Audio/{}/Lyrics", track.id.simple())).header("authorization", &auth).await.assert_status(204);
    assert!(!root.join("music/Album/1.lrc").exists());
    Ok(())
}

#[laravel::test(app = scan_app)]
async fn a_scan_refreshes_the_items_not_refreshed_within_the_interval(_app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let library = create!(Library { name: "Films", kind: "movies", paths: db::Json(vec!["movies".into()]), options: Some(json!({ "AutomaticRefreshIntervalDays": 1 })) }).await?;
    let file = "movies/Alien (1979)/Alien.mkv";
    std::fs::create_dir_all(root_of("scan").join("movies/Alien (1979)")).unwrap();
    std::fs::write(root_of("scan").join(file), b"x").unwrap();
    let old = Timestamp::from_second(laravel::now().timestamp().as_second() - 2 * DAY)?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Alien", sort_name: "alien", path: file, refreshed_at: Some(old) }).await?;

    ScanLibrary { library_id: library.id }.dispatch().await?;

    let refreshed = Item::find(movie.id).await?.and_then(|i| i.refreshed_at).expect("the movie was refreshed");
    assert!(refreshed.as_second() > old.as_second(), "{refreshed}");
    Ok(())
}
