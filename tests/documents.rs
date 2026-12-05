use app::models::{Document, Item, Library, Media, Stored};
use laravel::model::create;
use laravel::testing::prelude::*;

async fn movie() -> laravel::Result<Item> {
    let library = create!(Library { name: "Films", kind: "movies", paths: laravel::db::Json(vec!["/media/films".into()]) }).await?;
    let mut item = create!(Item { library_id: library.id, kind: "Movie", name: "Heat", sort_name: "Heat", runtime_seconds: 100 }).await?;
    item.save_media(Media { container: Some("mkv".into()), ..Default::default() }).await?;
    Ok(item)
}

#[laravel::test]
async fn destroying_an_item_deletes_its_document(_app: Application) -> laravel::Result<()> {
    let item = movie().await?;
    assert_eq!(Document::query().count().await?, 1);
    Item::destroy(vec![item.id]).await?;
    assert_eq!(Document::query().count().await?, 0);
    Ok(())
}

#[laravel::test]
async fn release_keeps_a_referenced_document(_app: Application) -> laravel::Result<()> {
    let item = movie().await?;
    Document::release([item.media_id]).await;
    assert_eq!(Document::query().count().await?, 1);
    Ok(())
}

#[laravel::test]
async fn sweep_deletes_orphans_and_keeps_owned_documents(_app: Application) -> laravel::Result<()> {
    let item = movie().await?;
    let orphan = create!(Document { data: Stored::from(Media::default()) }).await?;
    Document::sweep().await?;
    assert!(!Document::query().filter(Document::id.eq(orphan.id)).exists().await?);
    assert!(Document::query().filter(Document::id.eq(item.media_id.unwrap())).exists().await?);
    Ok(())
}

#[laravel::test]
async fn media_data_panics_unless_loaded(_app: Application) -> laravel::Result<()> {
    let item = movie().await?;
    let item = Item::find(item.id).await?.unwrap();
    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| item.media_data())).unwrap_err();
    let message = panic.downcast_ref::<String>().cloned().or_else(|| panic.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
    assert!(message.contains("isn't loaded"), "{message}");
    Ok(())
}
