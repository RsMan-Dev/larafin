//! Item and person images: the stored file as is, or a JPEG fitted to the requested box and cached on `local`.

use http::{HeaderValue, header};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use laravel::prelude::*;
use laravel::storage::{self, Disk};
use serde_json::Value;

use crate::jellyfin::resources;
use crate::models::{Item, Person};

#[laravel::query]
pub struct ImageQuery {
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
    pub fill_width: Option<u32>,
    pub fill_height: Option<u32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    #[default = 90]
    pub quality: u32,
}

/// `GET /items/{id}/images/{type}/{index?}`: clients load images without a token.
pub async fn item(Params((id, kind, index)): Params<(String, String, Option<usize>)>, Query(query): Query<ImageQuery>) -> laravel::Result<Response> {
    let id = resources::parse_id(&id).or_abort(404)?;
    // Clients ask for a person's portrait here too, by the person's id.
    let images = match Item::find(id).await? {
        Some(item) => item.images,
        None => Person::find(id).await?.or_abort(404)?.images,
    };
    serve(&images.unwrap_or_default(), &kind, index.unwrap_or(0), query).await
}

/// `GET /persons/{name}/images/{type}/{index?}`: the same images, from `people.images`.
pub async fn person(Params((name, kind, index)): Params<(String, String, Option<usize>)>, Query(query): Query<ImageQuery>) -> laravel::Result<Response> {
    let person = Person::first_where(Person::name.eq(&name)).await?.or_abort(404)?;
    serve(&person.images.unwrap_or_default(), &kind, index.unwrap_or(0), query).await
}

pub async fn serve(images: &Value, kind: &str, index: usize, query: ImageQuery) -> laravel::Result<Response> {
    let image = images.as_array().into_iter().flatten().filter(|i| i["type"] == kind).nth(index).or_abort(404)?;
    let (disk, path) = (image["disk"].as_str().or_abort(404)?, image["path"].as_str().or_abort(404)?);
    let original = storage::disk(disk)?;
    // A file gone from the media share since the scan is a missing image, not a server fault.
    original.exists(path).await?.then_some(()).or_abort(404)?;
    let size = image["width"].as_u64().zip(image["height"].as_u64());
    // Without a requested size, or without the stored size to fit it against, the file goes out untouched.
    let Some((w, h)) = size.and_then(|size| fit(size, &query)) else {
        return serve_file(&original, path);
    };
    let quality = query.quality.clamp(1, 100) as u8;
    let cache = storage::disk("local")?;
    let key = format!("images/{}-{w}x{h}-{quality}.jpg", resources::image_tag(image));
    if !cache.exists(&key).await? {
        let bytes = original.get(path).await?;
        let jpeg = tokio::task::spawn_blocking(move || encode(&bytes, w, h, quality)).await??;
        cache.put(&key, jpeg).await?;
    }
    serve_file(&cache, &key)
}

/// The size that fits the requested box, keeping the ratio and never enlarging; `None` when no size was asked.
fn fit((w0, h0): (u64, u64), query: &ImageQuery) -> Option<(u32, u32)> {
    let limit = |sizes: [Option<u32>; 3]| sizes.into_iter().flatten().min().map_or(f64::INFINITY, f64::from);
    let (bw, bh) = (limit([query.max_width, query.width, query.fill_width]), limit([query.max_height, query.height, query.fill_height]));
    if bw.is_infinite() && bh.is_infinite() {
        return None;
    }
    let scale = (bw / w0 as f64).min(bh / h0 as f64).min(1.0);
    Some(((w0 as f64 * scale).round().max(1.0) as u32, (h0 as f64 * scale).round().max(1.0) as u32))
}

/// Decodes and shrinks on a blocking thread, then encodes a JPEG (which has no alpha).
fn encode(bytes: &[u8], w: u32, h: u32, quality: u8) -> image::ImageResult<Vec<u8>> {
    let rgb = image::load_from_memory(bytes)?.resize_exact(w, h, FilterType::Triangle).into_rgb8();
    let mut out = Vec::new();
    rgb.write_with_encoder(JpegEncoder::new_with_quality(&mut out, quality))?;
    Ok(out)
}

fn serve_file(disk: &Disk, path: &str) -> laravel::Result<Response> {
    let mut response = disk.response(path)?.into_response();
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000"));
    Ok(response)
}
