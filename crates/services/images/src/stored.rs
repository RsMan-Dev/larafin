//! The image files kept on `local`: uploads are written and removed here, scanned images stay where they are.

use laravel::storage;

use larafin_db::Image;

/// The disk of a guide image's stored path: the downloads of the local cache, else the media disk.
pub fn guide_disk(path: &str) -> &'static str {
    if path.starts_with("images/uploads/") { "local" } else { "media" }
}

/// A picture's bytes onto `local`, as an image entry.
pub async fn store_bytes(bytes: Vec<u8>, kind: &str, name: &str) -> laravel::Result<Image> {
    let format = image::guess_format(&bytes).map_err(|_| laravel::abort(400))?;
    let (width, height) = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format).into_dimensions().map_err(|_| laravel::abort(400))?;
    let now = laravel::now().timestamp().as_second();
    let path = format!("images/uploads/{name}-{kind}-{now}.{}", format.extensions_str()[0]);
    storage::disk("local")?.put(&path, bytes).await?;
    let mut image = Image { kind: kind.into(), disk: "local".into(), path, blurhash: None, width: Some(width.into()), height: Some(height.into()), modified: Some(now), tag: None, extracted: false };
    image.stamp();
    Ok(image)
}

/// Deletes the file of an uploaded image; scanned images are not ours to remove.
pub async fn forget(image: &Image) -> laravel::Result<()> {
    if image.disk == "local" && image.path.starts_with("images/uploads/") {
        storage::disk("local")?.delete(&image.path).await?;
    }
    Ok(())
}
