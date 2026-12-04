use app::jellyfin::api::backup::{Target, restore_into};
use app::models::{User, disk_file};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

fn root() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("backup-base-{}", std::process::id()))
}

fn base_app() -> Application {
    let _ = std::fs::remove_dir_all(root());
    std::fs::create_dir_all(root()).unwrap();
    app::testing::configure().with_envs([("LOCAL_DISK_ROOT", root().to_str().unwrap())]).create()
}

#[laravel::test(app = base_app)]
async fn a_backup_archive_is_listed_and_restores_its_folders(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let viewer = User::factory().create().await?;
    let (t, v) = (token(&app, &admin).await, token(&app, &viewer).await);
    for (file, bytes) in [("trickplay/abc/320/0.jpg", "tile"), ("subtitles/uploaded/abc-2.srt", "sub")] {
        let path = disk_file("local", file)?;
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, bytes)?;
    }
    assert!(disk_file("local", "")?.starts_with(root()));

    app.post("/Backup/Create").header("authorization", format!("MediaBrowser Token=\"{}\"", v)).json(json!({})).await.assert_forbidden();
    let made = app.post("/Backup/Create").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "Trickplay": true, "Database": false })).await.assert_ok().json();
    let name = made["Path"].as_str().unwrap().to_owned();
    assert_eq!(made["Options"], json!({ "Metadata": false, "Trickplay": true, "Subtitles": false, "Database": false }));
    app.get("/Backup").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("0.Path", name.as_str());
    app.get(format!("/Backup/Manifest?path={name}")).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("ServerVersion", app::jellyfin::VERSION);
    app.get("/Backup/Manifest?path=../database.sqlite").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_not_found();
    app.post("/Backup/Restore").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "ArchiveFileName": "nope.tar.gz" })).await.assert_not_found();
    std::fs::write(disk_file("local", "backups/broken.tar.gz")?, b"not a tar")?;
    app.post("/Backup/Restore").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "ArchiveFileName": "broken.tar.gz" })).await.assert_not_found();
    let newer = std::env::temp_dir().join(format!("backup-newer-{}", std::process::id()));
    std::fs::create_dir_all(&newer)?;
    std::fs::write(newer.join("manifest.json"), br#"{"BackupEngineVersion":"2"}"#)?;
    let packed = std::process::Command::new("tar").arg("-czf").arg(disk_file("local", "backups/newer.tar.gz")?).arg("-C").arg(&newer).arg("manifest.json").status()?;
    assert!(packed.success());
    app.post("/Backup/Restore").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).json(json!({ "ArchiveFileName": "newer.tar.gz" })).await.assert_bad_request();
    std::fs::remove_dir_all(&newer)?;

    let root = std::env::temp_dir().join(format!("backup-restore-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root)?;
    let db = root.join("restored.sqlite");
    restore_into(&disk_file("local", &format!("backups/{name}"))?, &root, &Target::Sqlite(db.clone()))?;
    assert_eq!(std::fs::read(root.join("trickplay/abc/320/0.jpg"))?, b"tile");
    assert!(!root.join("subtitles").exists());
    assert!(!db.exists());
    std::fs::remove_dir_all(&root)?;
    std::fs::remove_dir_all(self::root())?;
    Ok(())
}
