use larafin_db::LazyJson;
use larafin_db::{Image, Item, Library};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;

fn cover() -> Image {
    Image { kind: "Primary".into(), disk: "jellyfin".into(), path: "data/cover.png".into(), width: Some(40), height: Some(20), modified: Some(1), ..Default::default() }
}

/// A film with a file on disk that already has a Primary image, and an album, which never gets one from a frame.
#[laravel::test]
async fn a_video_with_a_primary_image_and_an_album_are_left_alone(_app: Application) -> laravel::Result<()> {
    let library = create!(Library { name: "Films", kind: "movies", paths: db::Json(vec!["/media/films".into()]) }).await?;
    let film = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", path: "/media/films/heat.mkv", runtime_seconds: 5400, images: Some(LazyJson::from(vec![cover()])) }).await?;
    let album = create!(Item { library_id: library.id, kind: "MusicAlbum", name: "Live", sort_name: "Live", runtime_seconds: 600 }).await?;

    larafin_jobs::ExtractPrimary { item_id: film.id }.dispatch_sync().await?;
    larafin_jobs::ExtractPrimary { item_id: album.id }.dispatch_sync().await?;

    let film = Item::find(film.id).await?.unwrap();
    assert_eq!(film.images.as_deref().map(|i| i.len()), Some(1));
    assert_eq!(film.images.as_deref().and_then(|i| i.first()).map(|i| i.path.as_str()), Some("data/cover.png"));
    assert!(Item::find(album.id).await?.unwrap().images.is_none());
    Ok(())
}
