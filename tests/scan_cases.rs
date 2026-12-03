use app::models::{Item, Library, User};
use app::scan::scan;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

fn root() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("scan-cases-{}", std::process::id()))
}

/// Versions of one film, two stacked parts, and a film with a movie.nfo beside it.
fn media_app() -> Application {
    let root = root();
    let _ = std::fs::remove_dir_all(&root);
    let files = ["movies/Alien (1979)/Alien (1979) - 1080p.mkv", "movies/Alien (1979)/Alien (1979) - 4K.mkv", "movies/Heat (1995)/Heat cd1.mkv", "movies/Heat (1995)/Heat cd2.mkv", "movies/Ran (1985)/Ran (1985).mkv"];
    for file in files {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), b"").unwrap();
    }
    let nfo = r#"<movie><title>Ran</title><year>1985</year><genre>Drama</genre><uniqueid type="imdb">tt0089881</uniqueid><actor><name>Tatsuya Nakadai</name><role>Hidetora</role></actor></movie>"#;
    std::fs::write(root.join("movies/Ran (1985)/movie.nfo"), nfo).unwrap();
    let probe = root.join("ffprobe.sh");
    std::fs::write(&probe, "#!/bin/sh\necho '{\"format\":{\"duration\":\"60\"}}'").unwrap();
    std::fs::set_permissions(&probe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap()), ("FFPROBE", probe.to_str().unwrap())]).create()
}

#[laravel::test(app = media_app)]
async fn versions_parts_and_nfo_make_one_item_each(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let films = create!(Library { name: "Films", kind: "movies", paths: json!(["movies"]) }).await?;

    assert_eq!(scan(&films, "/nonexistent/ffprobe").await?.added, 4);
    assert_eq!(scan(&films, "/nonexistent/ffprobe").await?.added, 0);
    app.get("/Items?Recursive=true&IncludeItemTypes=Movie").header("x-emby-token", &t).await.assert_ok().assert_json_path("TotalRecordCount", 3);

    let alien = Item::query().filter(Item::name.eq("Alien") & Item::primary_version_id.is_null()).first_or_fail().await?;
    let shown = app.get(format!("/Items/{}", alien.id.simple())).header("x-emby-token", &t).await.assert_ok().json();
    assert_eq!(shown["MediaSourceCount"], 2);

    let heat = Item::query().filter(Item::name.eq("Heat")).first_or_fail().await?;
    let shown = app.get(format!("/Items/{}", heat.id.simple())).header("x-emby-token", &t).await.assert_ok().json();
    assert_eq!(shown["MediaSources"][0]["PartCount"], 2);
    assert_eq!(shown["MediaSources"][0]["AdditionalParts"], json!(["movies/Heat (1995)/Heat cd2.mkv"]));

    let ran = Item::query().filter(Item::name.eq("Ran")).first_or_fail().await?;
    let shown = app.get(format!("/Items/{}", ran.id.simple())).header("x-emby-token", &t).await.assert_ok().json();
    assert_eq!(shown["ProductionYear"], 1985);
    assert_eq!(shown["Genres"], json!(["Drama"]));
    assert_eq!(shown["ProviderIds"]["Imdb"], "tt0089881");
    assert_eq!(shown["People"][0]["Name"], "Tatsuya Nakadai");
    assert_eq!(shown["People"][0]["Role"], "Hidetora");

    app.post(format!("/items/{}/refresh", heat.id.simple())).header("x-emby-token", &t).await.assert_no_content();
    let shown = app.get(format!("/Items/{}", heat.id.simple())).header("x-emby-token", &t).await.assert_ok().json();
    assert_eq!(shown["MediaSources"][0]["PartCount"], 2);
    assert_eq!(shown["MediaSources"][0]["AdditionalParts"], json!(["movies/Heat (1995)/Heat cd2.mkv"]));
    assert_eq!(shown["MediaSources"][0]["RunTimeTicks"], 1_200_000_000);

    std::fs::remove_dir_all(root())?;
    Ok(())
}
