use app::models::{Item, Library, User};
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// The media root and the saved system configuration both live in a temporary folder.
fn fake_app() -> Application {
    let dir = std::env::temp_dir().join("larafin-path-substitutions-test");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("jellyfin/configuration")).unwrap();
    // `saved` reads the process environment, which `with_envs` does not set.
    unsafe { std::env::set_var("LOCAL_DISK_ROOT", &dir) };
    app::testing::configure().with_envs([("LOCAL_DISK_ROOT", dir.to_str().unwrap()), ("MEDIA_ROOT", dir.to_str().unwrap())]).create()
}

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

#[laravel::test(app = fake_app)]
async fn admins_see_the_path_under_the_configured_network_share(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["films".into()]) }).await?;
    let id = create!(Item { library_id: library.id, kind: "Movie", name: "Ronin", sort_name: "Ronin", path: "films/Ronin.mkv" }).await?.id.simple().to_string();
    let dir = std::env::temp_dir().join("larafin-path-substitutions-test");
    let file = dir.join("jellyfin/configuration/system.json");
    let auth = format!("MediaBrowser Token=\"{}\"", token(&app, &admin).await);

    std::fs::write(&file, json!({ "PathSubstitutions": [{ "From": dir.to_str().unwrap(), "To": r"\\nas\films" }] }).to_string()).unwrap();
    let shared = app.get(format!("/Items?Ids={id}&Fields=Path")).header("authorization", auth.clone()).await.assert_ok().json();
    assert_eq!(shared["Items"][0]["Path"], r"\\nas\films\films\Ronin.mkv", "{shared}");

    std::fs::write(&file, json!({ "PathSubstitutions": [] }).to_string()).unwrap();
    let local = app.get(format!("/Items?Ids={id}&Fields=Path")).header("authorization", auth).await.assert_ok().json();
    assert!(local["Items"][0]["Path"].as_str().is_some_and(|p| p.ends_with("films/Ronin.mkv") && !p.starts_with(r"\\nas")), "{local}");
    Ok(())
}
