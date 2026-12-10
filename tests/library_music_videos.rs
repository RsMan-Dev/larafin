use app::models::{Item, Library, User};
use app::scan::scan;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

/// One folder per test, so the parallel tests do not remove each other's files.
fn root(test: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("library-music-videos-{test}-{}", std::process::id()))
}

/// Clips in a folder (one with a NFO, one alone in its folder), a mixed library with a clip at its root and a film in
/// its folder, and a fake ffprobe whose tags name an artist, an album and a date.
fn media(test: &str) -> Application {
    let root = root(test);
    let _ = std::fs::remove_dir_all(&root);
    for file in ["clips/Artiste - Titre.mkv", "clips/Seul/Clip seul.mkv", "mixed/Court.mkv", "mixed/Film (2001)/Film (2001).mkv"] {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), "").unwrap();
    }
    std::fs::write(root.join("clips/Artiste - Titre.nfo"), "<musicvideo><year>1999</year><artist>Premier</artist><artist>Second</artist><album>Disque</album></musicvideo>").unwrap();
    let probe = root.join("ffprobe.sh");
    std::fs::write(&probe, "#!/bin/sh\necho '{\"format\":{\"duration\":\"60\",\"tags\":{\"artist\":\"Tag Artiste\",\"album\":\"Tag Album\",\"date\":\"2005\"}}}'").unwrap();
    std::fs::set_permissions(&probe, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap()), ("FFPROBE", probe.to_str().unwrap())]).create()
}

fn clips_app() -> Application {
    media("clips")
}

fn mixed_app() -> Application {
    media("mixed")
}

async fn token(app: &Application) -> laravel::Result<String> {
    let admin = create!(User { name: "root", password: "password", is_admin: true }).await?;
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(json!({ "Username": admin.name, "Pw": "password" })).await;
    Ok(login.json()["AccessToken"].as_str().unwrap().to_owned())
}

async fn items(library: &Library) -> laravel::Result<Vec<Item>> {
    Item::query().filter(Item::library_id.eq(library.id)).order_by(Item::name).get().await
}

#[laravel::test(app = clips_app)]
async fn a_musicvideos_library_makes_clips_with_their_artists(app: Application) -> laravel::Result<()> {
    let t = token(&app).await?;
    app.post("/Library/VirtualFolders?name=Clips&collectionType=musicvideos&paths=/media/clips&refreshLibrary=false").header("authorization", format!("MediaBrowser Token=\"{t}\"")).json(json!({})).await.assert_no_content();
    let library = Library::first_where(Library::name.eq("Clips")).await?.unwrap();
    assert_eq!(library.kind, "musicvideos");
    let probe = root("clips").join("ffprobe.sh");
    assert_eq!(scan(&library, probe.to_str().unwrap()).await?.added, 2);
    let clips = items(&library).await?;
    assert_eq!(clips.iter().map(|i| (i.name.as_str(), i.kind.as_str())).collect::<Vec<_>>(), [("Artiste - Titre", "MusicVideo"), ("Seul", "MusicVideo")]);
    assert_eq!((clips[0].year, clips[0].artists.as_ref().map(|a| a.value().clone())), (Some(1999), Some(vec!["Premier".to_owned(), "Second".to_owned()])));
    assert_eq!((clips[1].year, clips[1].artists.as_ref().map(|a| a.value().clone())), (Some(2005), Some(vec!["Tag Artiste".to_owned()])));
    assert_eq!((clips[0].album.as_deref(), clips[1].album.as_deref()), (Some("Disque"), Some("Tag Album")));
    Ok(())
}

#[laravel::test(app = mixed_app)]
async fn a_mixed_library_makes_a_video_at_its_root_and_a_movie_in_its_folder(app: Application) -> laravel::Result<()> {
    let t = token(&app).await?;
    app.post("/Library/VirtualFolders?name=Mixte&collectionType=mixed&paths=/media/mixed&refreshLibrary=false").header("authorization", format!("MediaBrowser Token=\"{t}\"")).json(json!({})).await.assert_no_content();
    let library = Library::first_where(Library::name.eq("Mixte")).await?.unwrap();
    assert_eq!(library.kind, "mixed");
    let probe = root("mixed").join("ffprobe.sh");
    assert_eq!(scan(&library, probe.to_str().unwrap()).await?.added, 2);
    let kinds: Vec<(String, String)> = items(&library).await?.into_iter().map(|i| (i.name, i.kind)).collect();
    assert_eq!(kinds, [("Court".to_owned(), "Video".to_owned()), ("Film (2001)".to_owned(), "Movie".to_owned())]);
    Ok(())
}
