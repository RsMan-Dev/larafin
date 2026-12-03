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

fn root(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("scan-cases-{}-{name}", std::process::id()))
}

/// A media folder `name` holding the files given as (path, content), and a fake ffprobe.
fn media_app(name: &str, files: &[(&str, &str)]) -> Application {
    let root = root(name);
    let _ = std::fs::remove_dir_all(&root);
    for &(file, content) in files {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), content).unwrap();
    }
    let probe = root.join("ffprobe.sh");
    std::fs::write(&probe, "#!/bin/sh\necho '{\"format\":{\"duration\":\"60\"}}'").unwrap();
    std::fs::set_permissions(&probe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap()), ("FFPROBE", probe.to_str().unwrap())]).create()
}

/// Versions of one film, two stacked parts, and a film with a movie.nfo beside it.
fn films_app() -> Application {
    let nfo = r#"<movie><title>Ran</title><year>1985</year><genre>Drama</genre><uniqueid type="imdb">tt0089881</uniqueid><actor><name>Tatsuya Nakadai</name><role>Hidetora</role></actor></movie>"#;
    media_app("films", &[("movies/Alien (1979)/Alien (1979) - 1080p.mkv", ""), ("movies/Alien (1979)/Alien (1979) - 4K.mkv", ""), ("movies/Heat (1995)/Heat cd1.mkv", ""), ("movies/Heat (1995)/Heat cd2.mkv", ""), ("movies/Ran (1985)/Ran (1985).mkv", ""), ("movies/Ran (1985)/movie.nfo", nfo)])
}

/// Two versions of one episode, a stack whose first part is there, and an episode with one version.
fn shows_app() -> Application {
    media_app("shows", &[("tv/Show (2020)/Season 1/Show S01E01 - 1080p.mkv", ""), ("tv/Show (2020)/Season 1/Show S01E01 - 720p.mkv", ""), ("tv/Stack (2020)/Season 1/Stack S01E01 cd1.mkv", ""), ("tv/Ver (2020)/Season 1/Ver S01E01 - 1080p.mkv", "")])
}

/// The JSON of the episode of the series `name` that is not a version of another one.
async fn episode(app: &Application, t: &str, name: &str) -> laravel::Result<serde_json::Value> {
    let series = Item::query().filter(Item::name.eq(name) & Item::kind.eq("Series")).first_or_fail().await?;
    let ep = Item::query().filter(Item::series_id.eq(series.id) & Item::kind.eq("Episode") & Item::primary_version_id.is_null()).first_or_fail().await?;
    Ok(app.get(format!("/Items/{}", ep.id.simple())).header("x-emby-token", t).await.assert_ok().json())
}

#[laravel::test(app = films_app)]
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

    std::fs::remove_dir_all(root("films"))?;
    Ok(())
}

#[laravel::test(app = shows_app)]
async fn episode_versions_and_parts_join_their_item(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let shows = create!(Library { name: "Shows", kind: "tvshows", paths: json!(["tv"]) }).await?;

    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.added, 4);
    assert_eq!(episode(&app, &t, "Show").await?["MediaSourceCount"], 2);
    assert_eq!(episode(&app, &t, "Stack").await?["MediaSources"][0]["PartCount"], 1);

    // A second part of the stack and a second version of Ver arrive after the first scan.
    std::fs::write(root("shows").join("tv/Stack (2020)/Season 1/Stack S01E01 cd2.mkv"), "")?;
    std::fs::write(root("shows").join("tv/Ver (2020)/Season 1/Ver S01E01 - 720p.mkv"), "")?;
    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.added, 1);
    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.added, 0);
    assert_eq!(episode(&app, &t, "Stack").await?["MediaSources"][0]["PartCount"], 2);
    assert_eq!(episode(&app, &t, "Ver").await?["MediaSourceCount"], 2);

    // A removed part updates the stack instead of removing it.
    std::fs::remove_file(root("shows").join("tv/Stack (2020)/Season 1/Stack S01E01 cd2.mkv"))?;
    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.added, 0);
    assert_eq!(episode(&app, &t, "Stack").await?["MediaSources"][0]["PartCount"], 1);

    std::fs::remove_dir_all(root("shows"))?;
    Ok(())
}
