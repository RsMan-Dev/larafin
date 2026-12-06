use std::io::Cursor;

use app::jellyfin::resources::image_tag;
use app::models::{Image, Item, Person};
use laravel::db;
use image::{ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;

fn png() -> laravel::Result<Vec<u8>> {
    let mut bytes = Cursor::new(Vec::new());
    RgbImage::from_pixel(40, 20, Rgb([200, 30, 30])).write_to(&mut bytes, ImageFormat::Png)?;
    Ok(bytes.into_inner())
}

/// An item whose one primary image is a 40x20 PNG on the `jellyfin` disk.
async fn item_with_cover() -> laravel::Result<Item> {
    storage::disk("jellyfin")?.put("data/cover.png", png()?).await?;
    let cover = Image { kind: "Primary".into(), disk: "jellyfin".into(), path: "data/cover.png".into(), width: Some(40), height: Some(20), modified: Some(1), ..Default::default() };
    create!(Item {
        kind: "Movie",
        name: "Cover",
        sort_name: "Cover",
        images: Some(db::Json(vec![cover])),
    })
    .await
}

#[laravel::test]
async fn an_image_without_a_size_is_served_as_stored(app: Application) -> laravel::Result<()> {
    let _jellyfin = storage::fake("jellyfin")?;
    let item = item_with_cover().await?;
    let response = app.get(&format!("/items/{}/images/Primary", item.id.simple())).await;
    response.assert_ok().assert_header_contains("content-type", "image/png").assert_header("cache-control", "public, max-age=31536000");
    assert_eq!(response.text(), String::from_utf8_lossy(&png()?).into_owned());
    let person = create!(Person { name: "Cover", images: item.images.clone() }).await?;
    app.get(&format!("/Items/{}/Images/Primary", person.id.simple())).await.assert_ok();
    // HEAD answers with the headers of GET and no body, on items and on the name images alike.
    let head = app.request(http::Method::HEAD, format!("/Items/{}/Images/Primary", item.id.simple())).await;
    head.assert_ok().assert_header_contains("content-type", "image/png");
    assert!(head.text().is_empty());
    let genre = app.get("/Genres/Drama/Images/Primary").await.status();
    assert_eq!(app.request(http::Method::HEAD, "/Genres/Drama/Images/Primary").await.status(), genre);
    Ok(())
}

#[laravel::test]
async fn a_requested_width_is_fitted_cached_and_served(app: Application) -> laravel::Result<()> {
    let _jellyfin = storage::fake("jellyfin")?;
    let local = storage::fake("local")?;
    let item = item_with_cover().await?;
    let key = format!("images/{}-box10x0-q90.jpg", image_tag(&item.images.as_ref().unwrap()[0]));
    let response = app.get(&format!("/items/{}/images/Primary?maxWidth=10", item.id.simple())).await;
    response.assert_ok().assert_header_contains("content-type", "image/jpeg");
    local.assert_exists(&key).await;
    let cached = local.get(&key).await?;
    let fitted = image::load_from_memory(&cached)?;
    assert_eq!((fitted.width(), fitted.height()), (10, 5));
    assert_eq!(response.text(), String::from_utf8_lossy(&cached).into_owned());
    Ok(())
}

#[laravel::test]
async fn a_tagged_image_once_cached_is_served_from_the_url_alone(app: Application) -> laravel::Result<()> {
    let _jellyfin = storage::fake("jellyfin")?;
    let _local = storage::fake("local")?;
    let item = item_with_cover().await?;
    let tag = image_tag(&item.images.as_ref().unwrap()[0]);
    let url = format!("/Items/{}/Images/Primary?fillWidth=10&quality=96&tag={tag}", item.id.simple());
    let first = app.get(&url).await;
    first.assert_ok().assert_header("cache-control", "public, max-age=31536000, immutable");
    // Neither the item nor the original is read again: the cached file answers.
    item.clone().delete().await?;
    storage::disk("jellyfin")?.delete("data/cover.png").await?;
    let again = app.get(&url).await;
    again.assert_ok().assert_header_contains("content-type", "image/jpeg");
    assert_eq!(again.text(), first.text());
    // A tag that is not a hex digest never reaches the disk.
    app.get(&format!("/Items/{}/Images/Primary?fillWidth=10&tag=..%2F..%2Fx", item.id.simple())).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn a_transparent_logo_keeps_its_alpha_when_fitted(app: Application) -> laravel::Result<()> {
    let _jellyfin = storage::fake("jellyfin")?;
    let local = storage::fake("local")?;
    let mut bytes = Cursor::new(Vec::new());
    RgbaImage::from_pixel(40, 20, Rgba([255, 255, 255, 0])).write_to(&mut bytes, ImageFormat::Png)?;
    storage::disk("jellyfin")?.put("data/logo.png", bytes.into_inner()).await?;
    let logo = Image { kind: "Logo".into(), disk: "jellyfin".into(), path: "data/logo.png".into(), width: Some(40), height: Some(20), modified: Some(1), ..Default::default() };
    let item = create!(Item { kind: "Movie", name: "Logo", sort_name: "Logo", images: Some(db::Json(vec![logo])) }).await?;
    let key = format!("images/{}-box10x0-q90.png", image_tag(&item.images.as_ref().unwrap()[0]));
    for _ in 0..2 {
        let response = app.get(&format!("/Items/{}/Images/Logo?maxWidth=10", item.id.simple())).await;
        response.assert_ok().assert_header_contains("content-type", "image/png");
    }
    assert_eq!(image::load_from_memory(&local.get(&key).await?)?.to_rgba8().get_pixel(0, 0)[3], 0);
    Ok(())
}
