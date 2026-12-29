use std::io::Cursor;

use app::models::LazyJson;
use app::models::{Image, Item, Library, Person, User};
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
        images: Some(LazyJson::from(vec![cover])),
    })
    .await
}

#[laravel::test]
async fn an_image_without_a_size_is_served_as_stored(app: Application) -> laravel::Result<()> {
    let _jellyfin = storage::fake("jellyfin")?;
    let item = item_with_cover().await?;
    let response = app.get(format!("/items/{}/images/Primary", item.id.simple())).await;
    response.assert_ok().assert_header_contains("content-type", "image/png").assert_header("cache-control", "public, max-age=31536000");
    assert_eq!(response.text(), String::from_utf8_lossy(&png()?).into_owned());
    let person = create!(Person { name: "Cover", images: item.images.as_ref().map(|j| db::Json(j.to_vec())) }).await?;
    app.get(format!("/Items/{}/Images/Primary", person.id.simple())).await.assert_ok();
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
    let key = format!("images/resized/{}-box10x0-q90.jpg", Image::cache_tag(&item.images.as_ref().unwrap()[0]));
    let response = app.get(format!("/items/{}/images/Primary?maxWidth=10", item.id.simple())).await;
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
    let local = storage::fake("local")?;
    let item = item_with_cover().await?;
    let tag = Image::cache_tag(&item.images.as_ref().unwrap()[0]);
    let url = format!("/Items/{}/Images/Primary?fillWidth=10&quality=96&tag={tag}", item.id.simple());
    let first = app.get(&url).await;
    first.assert_ok().assert_header("cache-control", "public, max-age=31536000, immutable");
    // Neither the item nor the original is read again: the cached file answers.
    item.clone().delete().await?;
    storage::disk("jellyfin")?.delete("data/cover.png").await?;
    let again = app.get(&url).await;
    again.assert_ok().assert_header_contains("content-type", "image/jpeg");
    assert_eq!(again.text(), first.text());
    // Baseline (SOF0) with 4:2:0 chroma, the cheapest JPEG to decode.
    let bytes = local.get(&format!("images/resized/{tag}-box10x0-q96.jpg")).await?;
    let sof = bytes.windows(2).position(|w| w == [0xFF, 0xC0]).expect("a baseline frame");
    assert_eq!(bytes[sof + 11], 0x22);
    // A client holding the file revalidates it for a 304.
    let etag = first.header("etag").expect("an ETag").to_owned();
    let revalidated = app.get(&url).header("if-none-match", etag.as_str()).await;
    assert_eq!(revalidated.status(), http::StatusCode::NOT_MODIFIED);
    revalidated.assert_header("etag", &etag);
    // A tag that is not a hex digest never reaches the disk.
    app.get(format!("/Items/{}/Images/Primary?fillWidth=10&tag=..%2F..%2Fx", item.id.simple())).await.assert_not_found();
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
    let item = create!(Item { kind: "Movie", name: "Logo", sort_name: "Logo", images: Some(LazyJson::from(vec![logo])) }).await?;
    let key = format!("images/resized/{}-box10x0-q90.png", Image::cache_tag(&item.images.as_ref().unwrap()[0]));
    for _ in 0..2 {
        let response = app.get(format!("/Items/{}/Images/Logo?maxWidth=10", item.id.simple())).await;
        response.assert_ok().assert_header_contains("content-type", "image/png");
    }
    assert_eq!(image::load_from_memory(&local.get(&key).await?)?.to_rgba8().get_pixel(0, 0)[3], 0);
    Ok(())
}

async fn token(app: &Application, user: &User) -> String {
    let auth = r#"MediaBrowser Client="Test", Device="Box", DeviceId="d1", Version="1""#;
    let login = app.post("/Users/AuthenticateByName").header("authorization", auth)
        .json(serde_json::json!({ "Username": user.name, "Pw": "password" })).await;
    login.json()["AccessToken"].as_str().unwrap().to_owned()
}

#[laravel::test]
async fn a_library_shows_the_backdrop_of_its_newest_item(app: Application) -> laravel::Result<()> {
    let _jellyfin = storage::fake("jellyfin")?;
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let library = create!(Library { name: "Films", kind: "movies", paths: db::Json(vec!["/media/films".into()]) }).await?;
    storage::disk("jellyfin")?.put("data/old.png", png()?).await?;
    let primary = Image { kind: "Primary".into(), disk: "jellyfin".into(), path: "data/old.png".into(), width: Some(40), height: Some(20), modified: Some(1), ..Default::default() };
    let old = create!(Item { library_id: library.id, kind: "Movie", name: "Old", sort_name: "Old", images: Some(LazyJson::from(vec![primary])) }).await?;
    storage::disk("jellyfin")?.put("data/backdrop.jpg", b"backdrop".to_vec()).await?;
    let backdrop = Image { kind: "Backdrop".into(), disk: "jellyfin".into(), path: "data/backdrop.jpg".into(), modified: Some(2), ..Default::default() };
    create!(Item { library_id: library.id, kind: "Movie", name: "New", sort_name: "New", images: Some(LazyJson::from(vec![backdrop.clone()])) }).await?;
    // The older item is aged so that the newer one is the last added, whatever the clock resolution.
    let days_ago = laravel::time::Timestamp::from_second(laravel::time::Timestamp::now().as_second() - 3 * 86_400).unwrap();
    db::table("items").filter(db::col("id").is_in(vec![old.id])).update(db::values! { created_at: days_ago }).await?;
    app.get("/UserViews").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok()
        .assert_json_path("Items.0.ImageTags.Primary", Image::cache_tag(&backdrop).as_str());
    let response = app.get(format!("/Items/{}/Images/Primary", library.id.simple())).await;
    response.assert_ok();
    assert_eq!(response.text(), "backdrop");
    Ok(())
}

#[laravel::test]
async fn an_empty_library_has_no_cover(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = token(&app, &user).await;
    let library = create!(Library { name: "Empty", kind: "movies", paths: db::Json(vec!["/media/empty".into()]) }).await?;
    let views = app.get("/UserViews").header("authorization", format!("MediaBrowser Token=\"{}\"", token)).await.assert_ok().json();
    assert!(views["Items"][0]["ImageTags"].as_object().unwrap().is_empty());
    app.get(format!("/Items/{}/Images/Primary", library.id.simple())).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn played_and_unplayed_badges_and_the_requested_format(app: Application) -> laravel::Result<()> {
    let _jellyfin = storage::fake("jellyfin")?;
    let _local = storage::fake("local")?;
    let item = item_with_cover().await?;
    let path = format!("/items/{}/images/Primary", item.id.simple());
    app.get(format!("{path}?maxWidth=40&percentPlayed=50&unplayedCount=3")).await.assert_ok().assert_header_contains("content-type", "image/jpeg");
    app.get(format!("{path}?percentPlayed=50&format=webp")).await.assert_ok().assert_header_contains("content-type", "image/webp");
    app.get(format!("{path}?format=png")).await.assert_ok().assert_header_contains("content-type", "image/png");
    app.get(format!("{path}?imageIndex=0")).await.assert_ok();
    app.get(format!("{path}?imageIndex=1")).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn genre_studio_and_music_genre_images_are_kept_by_name(app: Application) -> laravel::Result<()> {
    let _local = storage::fake("local")?;
    storage::disk("local")?.put("metadata/Genre/Rock/poster.jpg", png()?).await?;
    app.get("/Genres/Rock/Images/Primary").await.assert_ok();
    app.get("/Genres/Rock./Images/Primary").await.assert_ok();
    app.get("/Genres/Rock/Images/Backdrop").await.assert_not_found();
    app.get("/Genres/Rock/Images/Primary/1").await.assert_not_found();
    app.get("/Studios/Rock/Images/Primary").await.assert_not_found();
    app.get("/MusicGenres/Rock/Images/Primary").await.assert_not_found();
    app.get("/Genres/a..b/Images/Primary").await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn an_svg_logo_is_rasterised_to_the_requested_box(app: Application) -> laravel::Result<()> {
    let _jellyfin = storage::fake("jellyfin")?;
    let local = storage::fake("local")?;
    storage::disk("jellyfin")?.put("data/logo.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="red"/></svg>"#.to_vec()).await?;
    let logo = Image { kind: "Logo".into(), disk: "jellyfin".into(), path: "data/logo.svg".into(), width: Some(10), height: Some(10), modified: Some(1), ..Default::default() };
    let item = create!(Item { kind: "Movie", name: "Logo", sort_name: "Logo", images: Some(LazyJson::from(vec![logo.clone()])) }).await?;
    let response = app.get(format!("/items/{}/images/Logo?maxWidth=20", item.id.simple())).await;
    response.assert_ok().assert_header_contains("content-type", "image/png");
    // The fit never enlarges: a 10 px box stored size stays 10 px.
    let cached = local.get(&format!("images/resized/{}-box20x0-q90.png", Image::cache_tag(&logo))).await?;
    assert_eq!(image::load_from_memory(&cached)?.to_rgba8().dimensions(), (10, 10));
    Ok(())
}

#[laravel::test]
async fn a_scanned_svg_without_stored_size_is_drawn_at_its_own_size(app: Application) -> laravel::Result<()> {
    let _jellyfin = storage::fake("jellyfin")?;
    let local = storage::fake("local")?;
    storage::disk("jellyfin")?.put("data/scanned.svg", br#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="red"/></svg>"#.to_vec()).await?;
    let logo = Image { kind: "Logo".into(), disk: "jellyfin".into(), path: "data/scanned.svg".into(), modified: Some(1), ..Default::default() };
    let item = create!(Item { kind: "Movie", name: "Scanned", sort_name: "Scanned", images: Some(LazyJson::from(vec![logo.clone()])) }).await?;
    let response = app.get(format!("/items/{}/images/Logo?maxWidth=20", item.id.simple())).await;
    response.assert_ok().assert_header_contains("content-type", "image/png");
    let cached = local.get(&format!("images/resized/{}-box20x0-q90.png", Image::cache_tag(&logo))).await?;
    assert_eq!(image::load_from_memory(&cached)?.to_rgba8().dimensions(), (20, 10));
    Ok(())
}
