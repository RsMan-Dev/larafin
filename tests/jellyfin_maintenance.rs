use app::config::server::Server;
use app::jellyfin::api::dashboard::section;
use app::jellyfin::api::tasks::{Trigger, due};
use app::models::{Item, Library, User, UserPolicy};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

fn media_app() -> Application {
    media_in("maintenance-media")
}

/// Each test its own folder: a shared one is removed by one test while the other writes it.
fn tasks_app() -> Application {
    media_in("maintenance-tasks")
}

fn media_in(name: &str) -> Application {
    let root = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("movies/Alien (1979)")).unwrap();
    for file in ["alien.mkv", "alien.nfo", "alien-poster.jpg", "aliens.mkv"] {
        std::fs::write(root.join("movies/Alien (1979)").join(file), b"x").unwrap();
    }
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap())]).create()
}

fn lone_app() -> Application {
    let root = std::env::temp_dir().join(format!("maintenance-lone-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("movies/Heat (1995)")).unwrap();
    for file in ["heat.mkv", "heat.nfo"] {
        std::fs::write(root.join("movies/Heat (1995)").join(file), b"x").unwrap();
    }
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap())]).create()
}

#[laravel::test(app = lone_app)]
async fn a_movie_alone_in_its_folder_takes_the_folder_not_the_library(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let deleter = create!(User { name: "del", password: "password", policy: Some(app::models::LazyJson::from(UserPolicy { enable_content_deletion: true, ..UserPolicy::default() })) }).await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["movies".into()]) }).await?;
    let film = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", path: "movies/Heat (1995)/heat.mkv" }).await?;
    let deleter = token(&app, &deleter).await;
    app.delete(format!("/Items?ids={}", film.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", deleter)).await.assert_no_content();
    assert!(Item::find(film.id).await?.is_none());
    let root = std::env::temp_dir().join(format!("maintenance-lone-{}", std::process::id()));
    assert!(!root.join("movies/Heat (1995)").exists());
    assert!(root.join("movies").is_dir());
    Ok(())
}

#[laravel::test]
async fn a_startup_trigger_runs_its_task_when_the_server_boots(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let admin = token(&app, &admin).await;
    app.post("/ScheduledTasks/scan/Triggers").header("authorization", format!("MediaBrowser Token=\"{}\"", admin)).json(json!([{ "Type": "StartupTrigger" }])).await.assert_no_content();
    let config = laravel::config();
    assert!(section("tasks", config.section::<Server>()).await?["last_run"]["scan"].is_null());
    app.tick("startup-tasks").await?;
    assert!(section("tasks", config.section::<Server>()).await?["last_run"]["scan"].is_i64());
    Ok(())
}

#[laravel::test(app = media_app)]
async fn deleting_items_follows_the_content_deletion_policy(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let viewer = User::factory().create().await?;
    let deleter = create!(User { name: "del", password: "password", policy: Some(app::models::LazyJson::from(UserPolicy { enable_content_deletion: true, ..UserPolicy::default() })) }).await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["movies".into()]) }).await?;
    let film = create!(Item { library_id: library.id, kind: "Movie", name: "Alien", sort_name: "Alien", path: "movies/Alien (1979)/alien.mkv" }).await?;
    let id = film.id.simple().to_string();
    let (viewer, deleter) = (token(&app, &viewer).await, token(&app, &deleter).await);
    app.get(format!("/Items/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", viewer)).await.assert_ok().assert_json_path("CanDelete", false);
    app.get(format!("/Items/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", deleter)).await.assert_ok().assert_json_path("CanDelete", true);
    app.delete(format!("/Items/{id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", viewer)).await.assert_status(401);
    app.delete(format!("/Items?ids={id}")).header("authorization", format!("MediaBrowser Token=\"{}\"", deleter)).await.assert_no_content();
    assert!(Item::find(film.id).await?.is_none());
    let dir = std::env::temp_dir().join(format!("maintenance-media-{}/movies/Alien (1979)", std::process::id()));
    let mut left: Vec<String> = std::fs::read_dir(&dir)?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    left.sort();
    assert_eq!(left, ["aliens.mkv"]);
    Ok(())
}

#[laravel::test(app = tasks_app)]
async fn admin_tasks_devices_logs_and_library_notices(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let viewer = User::factory().create().await?;
    let (t, v) = (token(&app, &admin).await, token(&app, &viewer).await);
    let daily = json!([{ "Type": "DailyTrigger", "TimeOfDayTicks": 108_000_000_000_i64 }]);
    app.post("/ScheduledTasks/scan/Triggers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!([{ "Type": "Hourly" }])).await.assert_bad_request();
    app.post("/ScheduledTasks/scan/Triggers").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(daily.clone()).await.assert_no_content();
    app.get("/ScheduledTasks/scan").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("Triggers.0.TimeOfDayTicks", 108_000_000_000_i64);
    app.delete("/ScheduledTasks/Running/scan").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.delete("/ScheduledTasks/Running/nope").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_not_found();

    app.post("/Devices/Options?id=d1").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "CustomName": "Salon" })).await.assert_no_content();
    app.get("/Devices/Options?id=d1").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("CustomName", "Salon");
    app.get("/Devices").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("Items.0.CustomName", "Salon");

    app.get("/System/Logs").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok();
    app.get("/System/Logs/Log?name=../.env").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_not_found();
    app.post("/System/Restart").header("authorization", format!("MediaBrowser Token=\"{}\"", v)).await.assert_forbidden();
    app.post("/System/Shutdown").header("authorization", format!("MediaBrowser Token=\"{}\"", v)).await.assert_forbidden();

    create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["movies".into()]) }).await?;
    app.post("/Library/VirtualFolders/Paths/Update").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "Name": "Films", "PathInfo": { "Path": "/media/movies" } })).await.assert_no_content();
    app.post("/Library/VirtualFolders/Paths/Update").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "Name": "Films", "PathInfo": { "Path": "/media/tv" } })).await.assert_not_found();
    app.post("/Library/Movies/Added").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    app.post("/Library/Media/Removed").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_not_found();
    // Jellyfin lets any signed-in user report an external change.
    app.post("/Library/Series/Updated").header("authorization", format!("MediaBrowser Token=\"{}\"", v)).await.assert_no_content();
    Ok(())
}

#[test]
fn triggers_fire_at_their_time() {
    let trigger = |v| serde_json::from_value::<Trigger>(v).unwrap();
    let at = |s: &str| s.parse::<laravel::time::ZonedDateTime>().unwrap();
    let monday_3am = at("2026-11-30T03:00:00+00:00[UTC]");
    let daily = trigger(json!({ "Type": "DailyTrigger", "TimeOfDayTicks": 108_000_000_000_i64 }));
    assert!(due(&daily, &monday_3am, None, false));
    assert!(!due(&daily, &at("2026-11-30T03:01:00+00:00[UTC]"), None, false));
    let weekly = trigger(json!({ "Type": "WeeklyTrigger", "DayOfWeek": "Monday", "TimeOfDayTicks": 108_000_000_000_i64 }));
    assert!(due(&weekly, &monday_3am, None, false));
    assert!(!due(&weekly, &at("2026-12-01T03:00:00+00:00[UTC]"), None, false));
    let hourly = trigger(json!({ "Type": "IntervalTrigger", "IntervalTicks": 36_000_000_000_i64 }));
    let now = monday_3am.timestamp().as_second();
    assert!(due(&hourly, &monday_3am, None, false));
    assert!(!due(&hourly, &monday_3am, Some(now - 1800), false));
    assert!(due(&hourly, &monday_3am, Some(now - 3600), false));
    assert!(!due(&hourly, &monday_3am, None, true) && due(&trigger(json!({ "Type": "StartupTrigger" })), &monday_3am, None, true));
    assert!(serde_json::from_value::<Trigger>(json!({ "Type": "WeeklyTrigger", "DayOfWeek": "Someday" })).is_err());
}

#[laravel::test]
async fn scan_runs_every_twelve_hours_until_the_admin_saves_triggers(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let admin = token(&app, &admin).await;
    let task = app.get("/ScheduledTasks/scan").header("authorization", format!("MediaBrowser Token=\"{}\"", admin)).await.assert_ok().json();
    assert_eq!(task["Triggers"][0]["Type"], "IntervalTrigger");
    assert_eq!(task["Triggers"][0]["IntervalTicks"], 432_000_000_000_i64);
    // Jellyfin's id for its library scan, which clients and scripts call by.
    assert_eq!(task["Id"], "7738148ffcd07979c7ceb148e06b3aed");
    app.get("/ScheduledTasks/7738148ffcd07979c7ceb148e06b3aed").header("authorization", format!("MediaBrowser Token=\"{}\"", admin)).await.assert_ok().assert_json_path("Key", "RefreshLibrary");
    app.post("/ScheduledTasks/scan/Triggers").header("authorization", format!("MediaBrowser Token=\"{}\"", admin)).json(json!([])).await.assert_no_content();
    let saved = app.get("/ScheduledTasks/scan").header("authorization", format!("MediaBrowser Token=\"{}\"", admin)).await.assert_ok().json();
    assert!(saved["Triggers"].as_array().unwrap().is_empty());
    Ok(())
}

fn episodes_app() -> Application {
    let root = std::env::temp_dir().join(format!("maintenance-episodes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("tv/Show/Season 1")).unwrap();
    for file in ["S01E01.mkv", "S01E01.fr.srt", "S01E01-thumb.jpg", "S01E01-E02.mkv"] {
        std::fs::write(root.join("tv/Show/Season 1").join(file), b"x").unwrap();
    }
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap())]).create()
}

#[laravel::test(app = episodes_app)]
async fn deleting_an_episode_keeps_the_double_episode_sharing_its_name(app: Application) -> laravel::Result<()> {
    let _local = laravel::storage::fake("local")?;
    let deleter = create!(User { name: "del", password: "password", policy: Some(app::models::LazyJson::from(UserPolicy { enable_content_deletion: true, ..UserPolicy::default() })) }).await?;
    let library = create!(Library { name: "Séries", kind: "tvshows", paths: laravel::db::Json(vec!["tv".into()]) }).await?;
    let episode = create!(Item { library_id: library.id, kind: "Episode", name: "Pilot", sort_name: "Pilot", path: "tv/Show/Season 1/S01E01.mkv" }).await?;
    let deleter = token(&app, &deleter).await;
    app.delete(format!("/Items/{}", episode.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", deleter)).await.assert_no_content();
    let dir = std::env::temp_dir().join(format!("maintenance-episodes-{}/tv/Show/Season 1", std::process::id()));
    let left: Vec<String> = std::fs::read_dir(&dir)?.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    assert_eq!(left, ["S01E01-E02.mkv"]);
    Ok(())
}
