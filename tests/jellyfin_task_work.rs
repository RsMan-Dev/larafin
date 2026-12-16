use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use app::jellyfin::api::dashboard::save;
use app::jobs::task_work::{self, execute};
use app::jellyfin::resources::image_tag;
use app::models::LazyJson;
use app::models::{Activity, Image, Item, ItemPerson, Library, Person, User, disk_file};
use laravel::db;
use laravel::model::{create, joined, update};
use laravel::testing::prelude::*;
use serde_json::json;

const DAY: u64 = 86_400;

static RUN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A folder of the test's own: tests of this file run side by side in one process.
fn root(name: &str) -> PathBuf {
    let run = RUN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    std::env::temp_dir().join(format!("task-work-{name}-{}-{run}", std::process::id()))
}

/// A local disk and a media root of its own, with fake ffprobe and ffmpeg scripts.
fn work_app() -> Application {
    let (disk, media, bin) = (root("disk"), root("media"), root("bin"));
    for dir in [&disk, &media, &bin] {
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir).unwrap();
    }
    std::fs::create_dir_all(media.join("music/Album")).unwrap();
    for file in ["movie.mkv", "notes.txt", "music/Album/1.flac", "music/Album/2.flac", "music/single.flac"] {
        std::fs::write(media.join(file), b"x").unwrap();
    }
    script(&bin.join("ffprobe"), "echo 'packet,0.000000,K__'");
    // The album (concat list) is louder than a lone track.
    script(&bin.join("ffmpeg"), "case \"$*\" in *concat*) l=-10.0;; *) l=-14.0;; esac\necho \"[Parsed_ebur128_0] t: 1 I: -99.0 LUFS\" >&2\nprintf '  Summary:\\n    I:         %s LUFS\\n' $l >&2");
    app::testing::configure()
        .with_envs([
            ("LOCAL_DISK_ROOT", disk.to_str().unwrap()),
            ("MEDIA_ROOT", media.to_str().unwrap()),
            ("FFPROBE", bin.join("ffprobe").to_str().unwrap()),
            ("FFMPEG", bin.join("ffmpeg").to_str().unwrap()),
        ])
        .create()
}

fn script(path: &Path, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// Writes `path` as last modified `days` ago.
fn aged(path: &Path, days: u64) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, b"x").unwrap();
    std::fs::File::options().write(true).open(path).unwrap().set_modified(SystemTime::now() - Duration::from_secs(days * DAY + 60)).unwrap();
}

async fn admin_auth(app: &Application) -> String {
    create!(User { name: "root", password: "password", is_admin: true }).await.unwrap();
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": "root", "Pw": "password" })).await;
    format!("MediaBrowser Token=\"{}\"", login.json()["AccessToken"].as_str().unwrap())
}

async fn status(app: &Application, auth: &str, id: &str) -> serde_json::Value {
    app.get(format!("/ScheduledTasks/{id}")).header("authorization", auth).await.assert_ok().json()
}

#[laravel::test]
async fn clean_activity_log_keeps_the_retention_days_and_fails_on_a_negative_one(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let auth = admin_auth(&app).await;
    let old = create!(Activity { kind: "Test", name: "old" }).await?;
    let recent = create!(Activity { kind: "Test", name: "recent" }).await?;
    let mut aged_row = Activity::find(old.id).await?.unwrap();
    update!(aged_row { created_at: laravel::time::Timestamp::from_second(laravel::now().timestamp().as_second() - 31 * DAY as i64)? }).await?;
    // POST runs the queued job at once in tests (sync queue).
    app.post("/ScheduledTasks/Running/CleanActivityLog").header("authorization", &auth).await.assert_no_content();
    assert!(Activity::find(old.id).await?.is_none());
    assert!(Activity::find(recent.id).await?.is_some());
    let task = status(&app, &auth, "CleanActivityLog").await;
    assert_eq!((task["State"].as_str(), task["LastExecutionResult"]["Status"].as_str()), (Some("Idle"), Some("Completed")));
    assert!(task.get("CurrentProgressPercentage").is_none() && task["LastExecutionResult"].get("ErrorMessage").is_none());

    save("system", &json!({ "ActivityLogRetentionDays": -1 })).await?;
    execute("CleanActivityLog").await?;
    let result = &status(&app, &auth, "CleanActivityLog").await["LastExecutionResult"];
    assert_eq!(result["Status"], "Failed");
    assert_eq!(result["ErrorMessage"], "Activity Log Retention days must be at least 0. Currently: -1");
    assert_eq!(result["Key"], "CleanActivityLog");
    Ok(())
}

#[laravel::test(app = work_app)]
async fn delete_cache_files_takes_month_old_cache_and_day_old_larafin_temp(_app: Application) -> laravel::Result<()> {
    let at = |rel: &str| disk_file("local", rel).unwrap();
    aged(&at("attachments/a/old.ttf"), 31);
    aged(&at("attachments/a/new.ttf"), 0);
    aged(&at("subtitles/old.vtt"), 31);
    aged(&at("subtitles/uploaded/mine.srt"), 400);
    aged(&at("hls-cache/i/keyframes-1.csv"), 31);
    aged(&at("hls-cache/i/0.ts"), 31);
    aged(&at("trickplay/i/320/0.jpg"), 400);
    let temp = std::env::temp_dir();
    let (old_temp, other_temp) = (temp.join(format!("larafin-test-{}", std::process::id())), temp.join(format!("other-test-{}", std::process::id())));
    aged(&old_temp, 2);
    aged(&other_temp, 2);
    execute("DeleteCacheFiles").await?;
    let gone = |rel: &str| !at(rel).exists();
    assert!(gone("attachments/a/old.ttf") && gone("subtitles/old.vtt") && gone("hls-cache/i/keyframes-1.csv"));
    assert!(!gone("attachments/a/new.ttf") && !gone("subtitles/uploaded/mine.srt") && !gone("hls-cache/i/0.ts") && !gone("trickplay/i/320/0.jpg"));
    assert!(!old_temp.exists() && other_temp.exists());
    std::fs::remove_file(other_temp)?;
    Ok(())
}

#[laravel::test(app = work_app)]
async fn delete_cache_files_unlinks_resized_images_no_image_owns(_app: Application) -> laravel::Result<()> {
    let cover = Image { kind: "Primary".into(), disk: "local".into(), path: "images/uploads/cover.png".into(), modified: Some(1), ..Default::default() };
    let tag = image_tag(&cover);
    create!(Item { kind: "Movie", name: "Cover", sort_name: "Cover", images: Some(LazyJson::from(vec![cover])) }).await?;
    let at = |rel: &str| disk_file("local", rel).unwrap();
    let (kept, legacy) = (format!("images/{tag}-box10x0-q90.jpg"), format!("images/{tag}-10x5-90.jpg"));
    let (orphan, fresh) = (format!("images/{}-box10x0-q90.jpg", "a".repeat(32)), format!("images/{}-box20x0-q90.jpg", "b".repeat(32)));
    for (rel, days) in [(&kept, 2), (&legacy, 2), (&orphan, 2), (&fresh, 0)] {
        aged(&at(rel), days);
    }
    aged(&at("images/uploads/cover.png"), 400);
    execute("DeleteCacheFiles").await?;
    assert!(at(&kept).exists() && at(&fresh).exists() && at("images/uploads/cover.png").exists());
    assert!(!at(&legacy).exists() && !at(&orphan).exists());
    Ok(())
}

#[laravel::test(app = work_app)]
async fn delete_transcode_files_takes_day_old_segments_and_their_empty_folders(_app: Application) -> laravel::Result<()> {
    let at = |rel: &str| disk_file("local", rel).unwrap();
    aged(&at("hls-cache/i/0.ts"), 2);
    aged(&at("hls-cache/i/keyframes-1.csv"), 2);
    aged(&at("hls-cache/j/0.ts"), 2);
    aged(&at("hls-cache/k/0.ts"), 0);
    aged(&at("live-hls/c/0.ts"), 2);
    aged(&at("attachments/a/old.ttf"), 400);
    execute("DeleteTranscodeFiles").await?;
    assert!(!at("hls-cache/i/0.ts").exists() && !at("hls-cache/j").exists() && !at("live-hls/c").exists());
    assert!(at("hls-cache/i/keyframes-1.csv").exists() && at("hls-cache/k/0.ts").exists() && at("attachments/a/old.ttf").exists());
    Ok(())
}

#[laravel::test]
async fn clean_log_files_leaves_the_logger_files_and_recent_ones(_app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let logs = app::jellyfin::api::maintenance::folder();
    let pid = std::process::id();
    let (old, rotated, recent) = (logs.join(format!("old-{pid}.txt")), logs.join(format!("laravel.test-{pid}.log")), logs.join(format!("new-{pid}.txt")));
    aged(&old, 4);
    aged(&rotated, 4);
    aged(&recent, 2);
    execute("CleanLogFiles").await?;
    let kept = (old.exists(), rotated.exists(), recent.exists());
    let _ = (std::fs::remove_file(&rotated), std::fs::remove_file(&recent));
    assert_eq!(kept, (false, true, true));
    Ok(())
}

/// VACUUM cannot run in the transaction a refreshed test database lives in: this one is a migrated file of its own.
fn plain_app() -> Application {
    let file = root("db").with_extension("sqlite");
    let _ = std::fs::remove_file(&file);
    let url = format!("sqlite://{}?mode=rwc", file.display());
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([("APP_ENV", "testing"), ("DATABASE_URL", url.as_str()), ("CACHE_STORE", "memory"), ("QUEUE_CONNECTION", "sync"), ("SESSION_DRIVER", "memory"), ("BCRYPT_ROUNDS", "4"), ("SEARCH_ENGINE", "database"), ("BROADCAST_CONNECTION", "discard")])
        .create()
}

#[laravel::test(app = plain_app)]
async fn optimize_database_completes(app: Application) -> laravel::Result<()> {
    app.command("migrate").await.assert_successful();
    let auth = admin_auth(&app).await;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["movies".into()]) }).await?;
    create!(Item { library_id: library.id, kind: "Movie", name: "A", sort_name: "a" }).await?;
    execute("OptimizeDatabaseTask").await?;
    let result = &status(&app, &auth, "OptimizeDatabaseTask").await["LastExecutionResult"];
    assert_eq!(result["Status"], "Completed", "{result}");
    Ok(())
}

#[laravel::test(app = plain_app)]
async fn download_tasks_complete_without_extensions(app: Application) -> laravel::Result<()> {
    app.command("migrate").await.assert_successful();
    let auth = admin_auth(&app).await;
    execute("DownloadSubtitles").await?;
    execute("DownloadLyrics").await?;
    for id in ["DownloadSubtitles", "DownloadLyrics"] {
        let result = &status(&app, &auth, id).await["LastExecutionResult"];
        assert_eq!(result["Status"], "Completed", "{result}");
    }
    Ok(())
}

#[laravel::test]
async fn refresh_people_drops_the_people_no_item_credits(_app: Application) -> laravel::Result<()> {
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["movies".into()]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "heat" }).await?;
    let (mann, gone) = (create!(Person { name: "Michael Mann" }).await?, create!(Person { name: "Nobody" }).await?);
    movie.people().attach([(&mann, joined!(ItemPerson { kind: "Director" }))]).await?;
    execute("RefreshPeople").await?;
    assert!(Person::find(mann.id).await?.is_some());
    assert!(Person::find(gone.id).await?.is_none());
    Ok(())
}

#[laravel::test(app = work_app)]
async fn keyframe_extraction_reads_the_key_frames_of_existing_videos(_app: Application) -> laravel::Result<()> {
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["".into()]) }).await?;
    let movie = create!(Item { library_id: library.id, kind: "Movie", name: "A", sort_name: "a", path: "movie.mkv" }).await?;
    let missing = create!(Item { library_id: library.id, kind: "Movie", name: "B", sort_name: "b", path: "missing.mkv" }).await?;
    let text = create!(Item { library_id: library.id, kind: "Movie", name: "C", sort_name: "c", path: "notes.txt" }).await?;
    let indexed = create!(Item { library_id: library.id, kind: "Movie", name: "D", sort_name: "d", path: "indexed.mkv" }).await?;
    std::fs::write(indexed.local_path()?, super::jellyfin_hls::indexed_matroska()).unwrap();
    execute("KeyframeExtraction").await?;
    let csvs = |item: &Item| std::fs::read_dir(disk_file("local", &format!("hls-cache/{}", item.id.simple())).unwrap()).map(|d| d.count()).unwrap_or(0);
    assert_eq!((csvs(&movie), csvs(&missing), csvs(&text), csvs(&indexed)), (1, 0, 0, 0));
    Ok(())
}

#[laravel::test(app = work_app)]
async fn audio_normalization_measures_albums_and_tracks_of_lufs_libraries(_app: Application) -> laravel::Result<()> {
    let music = create!(Library { name: "Music", kind: "music", paths: laravel::db::Json(vec!["music".into()]), options: Some(json!({ "EnableLUFSScan": true })) }).await?;
    let other = create!(Library { name: "Other", kind: "music", paths: laravel::db::Json(vec!["music".into()]) }).await?;
    let album = create!(Item { library_id: music.id, kind: "MusicAlbum", name: "Album", sort_name: "album", path: "music/Album" }).await?;
    let one = create!(Item { library_id: music.id, parent_id: Some(album.id), kind: "Audio", name: "1", sort_name: "1", path: "music/Album/1.flac" }).await?;
    create!(Item { library_id: music.id, parent_id: Some(album.id), kind: "Audio", name: "2", sort_name: "2", path: "music/Album/2.flac" }).await?;
    let tagged = create!(Item { library_id: music.id, kind: "Audio", name: "T", sort_name: "t", path: "music/single.flac", normalization_gain: Some(1.5) }).await?;
    let skipped = create!(Item { library_id: other.id, kind: "Audio", name: "S", sort_name: "s", path: "music/single.flac" }).await?;
    execute("AudioNormalization").await?;
    let mut found = Vec::new();
    for id in [album.id, one.id, tagged.id, skipped.id] {
        found.push(Item::find(id).await?.unwrap().normalization_gain);
    }
    assert_eq!(found, [Some(-8.0), Some(-4.0), Some(1.5), None]);
    Ok(())
}

#[laravel::test]
async fn a_running_task_shows_its_progress_and_stops_on_request(app: Application) -> laravel::Result<()> {
    let auth = admin_auth(&app).await;
    let queue = laravel::queue::fake();
    app.post("/ScheduledTasks/Running/CleanLogFiles").header("authorization", &auth).await.assert_no_content();
    assert_eq!(queue.pushed::<app::jobs::RunTask>().iter().map(|p| p.job().id.clone()).collect::<Vec<_>>(), ["CleanLogFiles"]);

    laravel::cache::put(&task_work::progress_key("CleanLogFiles"), 42.0, 1.hours()).await?;
    let task = status(&app, &auth, "CleanLogFiles").await;
    assert_eq!((task["State"].as_str(), task["CurrentProgressPercentage"].as_f64()), (Some("Running"), Some(42.0)));
    app.delete("/ScheduledTasks/Running/CleanLogFiles").header("authorization", &auth).await.assert_no_content();
    assert_eq!(status(&app, &auth, "CleanLogFiles").await["State"], "Cancelling");
    Ok(())
}

#[laravel::test]
async fn a_task_left_running_by_a_killed_worker_runs_again(app: Application) -> laravel::Result<()> {
    let auth = admin_auth(&app).await;
    laravel::cache::put(&task_work::progress_key("KeyframeExtraction"), 0.0, 1.days()).await?;
    let queue = laravel::queue::fake();
    app.post("/ScheduledTasks/Running/KeyframeExtraction").header("authorization", &auth).await.assert_no_content();
    assert_eq!(queue.pushed::<app::jobs::RunTask>().len(), 1);
    Ok(())
}

#[laravel::test]
async fn trickplay_runs_only_for_libraries_that_enable_it(app: Application) -> laravel::Result<()> {
    let auth = admin_auth(&app).await;
    let on = create!(Library { name: "On", kind: "movies", paths: db::Json(vec!["".into()]), options: Some(json!({ "EnableTrickplayImageExtraction": true })) }).await?;
    let off = create!(Library { name: "Off", kind: "movies", paths: db::Json(vec!["".into()]) }).await?;
    let mut ids = Vec::new();
    for library in [&on, &off] {
        let mut item = create!(Item { library_id: library.id, kind: "Movie", name: "A", sort_name: "a", path: "a.mkv", runtime_seconds: 60 }).await?;
        item.save_media(serde_json::from_value::<app::models::Stored>(json!({ "streams": [{ "index": 0, "type": "Video" }] })).unwrap()).await?;
        ids.push(item.id);
    }
    let queue = laravel::queue::fake();
    app.post("/ScheduledTasks/Running/trickplay").header("authorization", &auth).await.assert_no_content();
    assert_eq!(queue.pushed::<app::jobs::GenerateTrickplay>().iter().map(|p| p.job().item_id).collect::<Vec<_>>(), [ids[0]]);
    Ok(())
}

/// An enabled extension with a task of its own, its folder apart from the other tests' ones.
fn extension_app() -> Application {
    let root = root("extensions");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("stats")).unwrap();
    std::fs::write(root.join("stats/extension.json"), r#"{ "id": "stats", "name": "Stats", "version": "1.0.0", "api": 1, "hooks": ["tasks"], "tasks": [{ "name": "purge", "title": "Delete the old plays", "hours": 24 }] }"#).unwrap();
    std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/extensions/hello.wasm"), root.join("stats/server.wasm")).unwrap();
    app::testing::configure().with_envs([("EXTENSIONS_ROOT", root.to_str().unwrap())]).create()
}

#[laravel::test(app = extension_app)]
async fn an_extension_task_is_listed_under_its_extension(app: Application) -> laravel::Result<()> {
    let auth = admin_auth(&app).await;
    app::extensions::unload_all().await;
    app::extensions::load_all().await?;
    let tasks = app.get("/ScheduledTasks").header("authorization", &auth).await.assert_ok().json();
    let task = tasks.as_array().unwrap().iter().find(|t| t["Key"] == "extension:stats:purge").unwrap().clone();
    assert_eq!((task["Name"].as_str(), task["Category"].as_str(), task["State"].as_str()), (Some("Delete the old plays"), Some("Stats"), Some("Idle")));
    assert_eq!(task["Triggers"][0]["Type"], "IntervalTrigger");
    let id = task["Id"].as_str().unwrap();
    assert_eq!(status(&app, &auth, id).await["Name"], "Delete the old plays");
    app::extensions::unload_all().await;
    Ok(())
}
