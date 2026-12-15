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
    let nfo = r#"<movie><title>Ran</title><year>1985</year><genre>Drama</genre><uniqueid type="imdb">tt0089881</uniqueid><actor><name>Tatsuya Nakadai</name><role>Hidetora</role></actor><actor><name>Akira Terao</name><role>Taro</role></actor></movie>"#;
    media_app("films", &[("movies/Alien (1979)/Alien (1979) - 1080p.mkv", ""), ("movies/Alien (1979)/Alien (1979) - 4K.mkv", ""), ("movies/Heat (1995)/Heat cd1.mkv", ""), ("movies/Heat (1995)/Heat cd2.mkv", ""), ("movies/Ran (1985)/Ran (1985).mkv", ""), ("movies/Ran (1985)/movie.nfo", nfo)])
}

/// Versions of one episode, a stack whose first part is there, an episode with one version, and a version named by
/// the words its two files share.
fn shows_app() -> Application {
    media_app("shows", &[("tv/Show (2020)/Season 1/Show S01E01 - 1080p.mkv", ""), ("tv/Show (2020)/Season 1/Show S01E01 - 720p.mkv", ""), ("tv/Stack (2020)/Season 1/Stack S01E01 cd1.mkv", ""), ("tv/Ver (2020)/Season 1/Ver S01E01 - 1080p.mkv", ""), ("tv/Pilot (2020)/Season 1/Pilot S01E02 - Pilot.mkv", ""), ("tv/Pilot (2020)/Season 1/Pilot S01E02 - Pilot - 720p.mkv", "")])
}

/// An episode file naming two episodes, and a plain one.
fn ranges_app() -> Application {
    media_app("ranges", &[("tv/Range (2020)/Season 1/Range S01E01-E02.mkv", ""), ("tv/Plain (2020)/Season 1/Plain S01E01.mkv", "")])
}

/// Two versions of one film, the plain file first.
fn dune_app() -> Application {
    media_app("versions", &[("movies/Dune (2021)/Dune (2021).mkv", ""), ("movies/Dune (2021)/Dune (2021) - 720p.mkv", "")])
}

/// The JSON of the episode of the series `name` that is not a version of another one.
async fn episode(app: &Application, t: &str, name: &str) -> laravel::Result<serde_json::Value> {
    let series = Item::query().filter(Item::name.eq(name) & Item::kind.eq("Series")).first_or_fail().await?;
    let ep = Item::query().filter(Item::series_id.eq(series.id) & Item::kind.eq("Episode") & Item::primary_version_id.is_null()).first_or_fail().await?;
    Ok(app.get(format!("/Items/{}", ep.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json())
}

/// The names of the MediaSources of an item JSON, sorted.
fn source_names(item: &serde_json::Value) -> Vec<String> {
    let mut names: Vec<String> = item["MediaSources"].as_array().into_iter().flatten().map(|s| s["Name"].as_str().unwrap_or_default().to_owned()).collect();
    names.sort();
    names
}

#[laravel::test(app = films_app)]
async fn versions_parts_and_nfo_make_one_item_each(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let films = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["movies".into()]) }).await?;

    assert_eq!(scan(&films, "/nonexistent/ffprobe").await?.added, 4);
    assert_eq!(scan(&films, "/nonexistent/ffprobe").await?.added, 0);
    app.get("/Items?Recursive=true&IncludeItemTypes=Movie").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 3);

    // A movie in its own folder is named by it, year included, as Jellyfin's resolver does; an NFO title wins.
    let alien = Item::query().filter(Item::name.eq("Alien (1979)") & Item::primary_version_id.is_null()).first_or_fail().await?;
    // Its id is the one Jellyfin gives the same file, so switching servers keeps it.
    assert_eq!(Some(alien.id), app::jellyfin::name_id::item_id("Movie", alien.path.as_deref().unwrap()));
    let shown = app.get(format!("/Items/{}", alien.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(shown["MediaSourceCount"], 2);
    assert_eq!((shown["SortName"].as_str(), shown["ProductionYear"].as_i64()), (Some("alien (0000001979)"), Some(1979)));
    // Its parent is the library's physical folder, which lists it and has the library then the root for ancestors.
    let folder = app::jellyfin::name_id::folder_id("movies").simple().to_string();
    assert_eq!(shown["ParentId"], folder.as_str());
    let auth = format!("MediaBrowser Token=\"{}\"", t);
    let page = app.get(format!("/Items?ParentId={folder}")).header("authorization", auth.as_str()).await.assert_ok().json();
    assert_eq!(page["TotalRecordCount"], 3);
    app.get(format!("/Items?ParentId={}", films.id.simple())).header("authorization", auth.as_str()).await.assert_ok().assert_json_path("TotalRecordCount", 3);
    let detail = app.get(format!("/Items/{folder}")).header("authorization", auth.as_str()).await.assert_ok().json();
    assert_eq!((detail["Type"].as_str(), detail["Name"].as_str()), (Some("Folder"), Some("movies")));
    let up = app.get(format!("/Items/{}/Ancestors", alien.id.simple())).header("authorization", auth.as_str()).await.assert_ok().json();
    assert_eq!((up[0]["Type"].as_str(), up[0]["ParentId"].as_str(), up[0]["Tags"].clone()), (Some("CollectionFolder"), up[1]["Id"].as_str(), json!([])));
    assert_eq!((up[1]["Type"].as_str(), up[1]["SortName"].as_str()), (Some("UserRootFolder"), Some("media folders")));

    let heat = Item::query().filter(Item::name.eq("Heat (1995)")).first_or_fail().await?;
    let shown = app.get(format!("/Items/{}", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(shown["PartCount"], 2);
    assert!(shown["MediaSources"][0].get("PartCount").is_none() && shown["MediaSources"][0].get("AdditionalParts").is_none());

    let ran = Item::query().filter(Item::name.eq("Ran")).first_or_fail().await?;
    let shown = app.get(format!("/Items/{}", ran.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(shown["ProductionYear"], 1985);
    assert_eq!(shown["Genres"], json!(["Drama"]));
    assert_eq!(shown["ProviderIds"]["Imdb"], "tt0089881");
    assert_eq!(shown["People"][0]["Name"], "Tatsuya Nakadai");
    assert_eq!(shown["People"][0]["Role"], "Hidetora");
    assert_eq!((shown["People"][1]["Name"].as_str(), shown["People"][1]["Role"].as_str()), (Some("Akira Terao"), Some("Taro")));

    app.post(format!("/items/{}/refresh", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_no_content();
    let shown = app.get(format!("/Items/{}", heat.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(shown["PartCount"], 2);
    assert_eq!(shown["MediaSources"][0]["RunTimeTicks"], 1_200_000_000);

    std::fs::remove_dir_all(root("films"))?;
    Ok(())
}

#[laravel::test(app = shows_app)]
async fn episode_versions_and_parts_join_their_item(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let shows = create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["tv".into()]) }).await?;

    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.added, 6);
    assert_eq!(Item::query().filter(Item::kind.eq("Season")).first_or_fail().await?.name, "Season 1");
    let show = episode(&app, &t, "Show").await?;
    assert_eq!(show["MediaSourceCount"], 2);
    assert_eq!(show["Name"], "Episode 1");
    assert_eq!(source_names(&show), ["Show S01E01 - 1080p", "Show S01E01 - 720p"]);
    let pilot = episode(&app, &t, "Pilot").await?;
    assert_eq!(pilot["Name"], "Pilot");
    assert_eq!(source_names(&pilot), ["Pilot S01E02 - Pilot", "Pilot S01E02 - Pilot - 720p"]);
    assert_eq!(episode(&app, &t, "Stack").await?["PartCount"], json!(null));

    // A second part of the stack and a second version of Ver arrive after the first scan.
    std::fs::write(root("shows").join("tv/Stack (2020)/Season 1/Stack S01E01 cd2.mkv"), "")?;
    std::fs::write(root("shows").join("tv/Ver (2020)/Season 1/Ver S01E01 - 720p.mkv"), "")?;
    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.added, 1);
    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.added, 0);
    assert_eq!(episode(&app, &t, "Stack").await?["PartCount"], 2);
    assert_eq!(episode(&app, &t, "Ver").await?["MediaSourceCount"], 2);

    // A removed part updates the stack instead of removing it.
    std::fs::remove_file(root("shows").join("tv/Stack (2020)/Season 1/Stack S01E01 cd2.mkv"))?;
    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.added, 0);
    assert_eq!(episode(&app, &t, "Stack").await?["PartCount"], json!(null));

    std::fs::remove_dir_all(root("shows"))?;
    Ok(())
}

#[laravel::test(app = dune_app)]
async fn removed_primary_hands_its_versions_over(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let films = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["movies".into()]) }).await?;

    assert_eq!(scan(&films, "/nonexistent/ffprobe").await?.added, 2);
    let plain = Item::query().filter(Item::name.eq("Dune (2021)") & Item::primary_version_id.is_null()).first_or_fail().await?;
    let shown = app.get(format!("/Items/{}", plain.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert_eq!(source_names(&shown), ["720p", "Dune (2021)"]);
    std::fs::remove_file(root("versions").join("movies/Dune (2021)/Dune (2021).mkv"))?;
    assert_eq!(scan(&films, "/nonexistent/ffprobe").await?.added, 0);

    app.get("/Items?Recursive=true&IncludeItemTypes=Movie").header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().assert_json_path("TotalRecordCount", 1);
    let dune = Item::query().filter(Item::name.eq("Dune (2021)") & Item::primary_version_id.is_null()).first_or_fail().await?;
    let shown = app.get(format!("/Items/{}", dune.id.simple())).header("authorization", format!("MediaBrowser Token=\"{}\"", t)).await.assert_ok().json();
    assert!(shown.get("MediaSourceCount").is_none(), "Jellyfin omits a count of one");

    std::fs::remove_dir_all(root("versions"))?;
    Ok(())
}

#[laravel::test(app = ranges_app)]
async fn a_file_of_several_episodes_has_an_index_range(app: Application) -> laravel::Result<()> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let t = token(&app, &admin).await;
    let shows = create!(Library { name: "Shows", kind: "tvshows", paths: laravel::db::Json(vec!["tv".into()]) }).await?;

    assert_eq!(scan(&shows, "/nonexistent/ffprobe").await?.added, 2);
    let range = episode(&app, &t, "Range").await?;
    assert_eq!((&range["IndexNumber"], &range["IndexNumberEnd"]), (&json!(1), &json!(2)));
    assert!(episode(&app, &t, "Plain").await?.get("IndexNumberEnd").is_none());

    std::fs::remove_dir_all(root("ranges"))?;
    Ok(())
}
