use app::models::{Item, Library, Stored, User, UserConfiguration};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// The system configuration is read from disk, so the tests share one folder that is set up once.
fn fake_app() -> Application {
    static SETUP: std::sync::Once = std::sync::Once::new();
    let dir = std::env::temp_dir().join("larafin-user-views-options-test");
    SETUP.call_once(|| {
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("jellyfin/configuration")).unwrap();
        // `saved` reads the process environment, which `with_envs` does not set.
        unsafe { std::env::set_var("LOCAL_DISK_ROOT", &dir) };
    });
    app::testing::configure().with_envs([("LOCAL_DISK_ROOT", dir.to_str().unwrap())]).create()
}

fn system_file() -> std::path::PathBuf {
    std::env::temp_dir().join("larafin-user-views-options-test/jellyfin/configuration/system.json")
}

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

async fn film(library: &Library, name: &str) -> laravel::Result<Item> {
    let media = json!({ "container": "mkv", "streams": [] });
    let mut item = create!(Item { library_id: library.id, kind: "Movie", name: name, sort_name: name, runtime_seconds: 100 }).await?;
    item.save_media(serde_json::from_value::<Stored>(media).unwrap()).await?;
    Ok(item)
}

fn view_of<'a>(views: &'a serde_json::Value, collection: &str) -> Vec<&'a serde_json::Value> {
    views["Items"].as_array().unwrap().iter().filter(|v| v["CollectionType"] == collection).collect()
}

#[laravel::test(app = fake_app)]
async fn the_folders_view_appears_with_the_setting_and_lists_the_libraries(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["/media/shows".into()]) }).await?;
    let token = token(&app, &user).await;
    let header = format!("MediaBrowser Token=\"{}\"", token);
    let views = app.get("/UserViews").header("authorization", &header).await.assert_ok().json();
    assert!(view_of(&views, "folders").is_empty(), "{views}");

    std::fs::write(system_file(), r#"{"EnableFolderView": true}"#).unwrap();
    let views = app.get("/UserViews").header("authorization", &header).await.assert_ok().json();
    let folders = view_of(&views, "folders");
    assert_eq!(folders.len(), 1, "{views}");
    let id = folders[0]["Id"].as_str().unwrap().to_owned();
    app.get(format!("/Items?parentId={id}")).header("authorization", &header).await
        .assert_ok()
        .assert_json_path("TotalRecordCount", 2)
        .assert_json_path("Items.0.Name", "Films")
        .assert_json_path("Items.1.Name", "Shows");
    std::fs::remove_file(system_file()).unwrap();
    Ok(())
}

#[laravel::test(app = fake_app)]
async fn grouped_libraries_of_one_kind_merge_into_one_view(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    let films = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let extra = create!(Library { name: "Films 4K", kind: "movies", paths: laravel::db::Json(vec!["/media/4k".into()]) }).await?;
    film(&films, "Heat").await?;
    film(&extra, "Thief").await?;
    let config = UserConfiguration { grouped_folders: vec![films.id.simple().to_string(), extra.id.simple().to_string()], ..Default::default() };
    laravel::model::update!(user { configuration: Some(config) }).await?;
    let token = token(&app, &user).await;
    let header = format!("MediaBrowser Token=\"{}\"", token);
    let views = app.get("/UserViews").header("authorization", &header).await.assert_ok().json();
    let merged = view_of(&views, "movies");
    assert_eq!(merged.len(), 1, "{views}");
    assert_eq!(merged[0]["Name"], "Movies");
    let id = merged[0]["Id"].as_str().unwrap().to_owned();
    app.get(format!("/Items?parentId={id}")).header("authorization", &header).await
        .assert_ok()
        .assert_json_path("TotalRecordCount", 2)
        .assert_json_path("Items.0.Name", "Heat")
        .assert_json_path("Items.1.Name", "Thief");
    Ok(())
}
