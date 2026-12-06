use app::models::{Item, Library};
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
async fn a_video_is_an_item_of_its_album(_app: Application) -> laravel::Result<()> {
    let photos = create!(Library { name: "Photos", kind: "photos", paths: db::Json(vec!["photos".to_owned()]) }).await?;

    assert_eq!(scan(&photos, "/nonexistent/ffprobe").await?.added, 2);
    let album = Item::query().filter(Item::kind.eq("PhotoAlbum")).first_or_fail().await?;
    let photo = Item::query().filter(Item::kind.eq("Photo")).first_or_fail().await?;
    assert_eq!(photo.parent_id, Some(album.id));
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
