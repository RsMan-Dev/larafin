use std::collections::HashMap;
use std::time::{Duration, UNIX_EPOCH};

use app::models::{Item, Library, User};
use app::scan::scan;
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

fn root() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("scan-photos-{}", std::process::id()))
}

/// Builds the app on a fresh photo folder: an album holding a picture and a video.
fn photos_app() -> Application {
    let root = root();
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("photos/Vacances")).unwrap();
    std::fs::write(root.join("photos/Vacances/a.jpg"), b"").unwrap();
    std::fs::write(root.join("photos/Vacances/clip.mp4"), b"").unwrap();
    app::testing::configure().with_envs([("MEDIA_ROOT", root.to_str().unwrap()), ("FFPROBE", "/nonexistent/ffprobe")]).create()
}

#[laravel::test(app = photos_app)]
async fn a_video_is_an_item_of_its_album(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let photos = create!(Library { name: "Photos", kind: "photos", paths: db::Json(vec!["photos".to_owned()]) }).await?;
    // A photo without EXIF is dated by its file: 2019-07-14T15:30:00Z.
    std::fs::File::options().write(true).open(root().join("photos/Vacances/a.jpg"))?.set_modified(UNIX_EPOCH + Duration::from_secs(1_563_118_200))?;

    assert_eq!(scan(&photos, "/nonexistent/ffprobe").await?.added, 2);
    let album = Item::query().filter(Item::kind.eq("PhotoAlbum")).first_or_fail().await?;
    let photo = Item::query().filter(Item::kind.eq("Photo")).first_or_fail().await?;
    assert_eq!(photo.parent_id, Some(album.id));
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth).json(HashMap::from([("Username", user.name.as_str()), ("Pw", "password")])).await;
    let token = login.json()["AccessToken"].as_str().unwrap().to_owned();
    app.get(format!("/items/{}?Fields=DateCreated", photo.id.simple())).header("authorization", format!("MediaBrowser Token=\"{token}\"")).await.assert_ok()
        .assert_json_path("DateCreated", "2019-07-14T15:30:00.0000000Z")
        .assert_json_missing_path("PremiereDate");
    // The album shows its first photo, as Jellyfin's album picture.
    assert_eq!(album.images.as_deref().and_then(|i| i.first()).map(|i| i.path.as_str()), Some("photos/Vacances/a.jpg"));
    let video = Item::query().filter(Item::kind.eq("Video")).first_or_fail().await?;
    assert_eq!((video.name.as_str(), video.parent_id), ("clip", Some(album.id)));

    std::fs::remove_file(root().join("photos/Vacances/clip.mp4"))?;
    assert_eq!(scan(&photos, "/nonexistent/ffprobe").await?.removed, 1);
    assert_eq!(Item::query().filter(Item::kind.eq("Video")).get().await?.len(), 0);

    std::fs::remove_dir_all(root())?;
    Ok(())
}
