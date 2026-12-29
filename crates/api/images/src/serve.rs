use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use http::{HeaderValue, header};
use laravel::container::singleton;
use laravel::prelude::*;
use laravel::storage::{self, Disk};
use tokio::sync::Semaphore;

use larafin_db::Image;

use crate::cache::{etag, find, stem};
use crate::query::{ImageQuery, asked, quality};
use crate::resize::encode;

pub(crate) async fn serve(images: &[Image], kind: &str, index: usize, query: ImageQuery) -> laravel::Result<Response> {
    let image = images.iter().filter(|i| i.kind == kind).nth(index).or_abort(404)?;
    let versioned = query.tag.is_some();
    let original = storage::disk(&image.disk)?;
    let path = image.path.as_str();
    // A file gone from the media share since the scan is a missing image, not a server fault.
    original.exists(path).await?.then_some(()).or_abort(404)?;
    let size = image.width.zip(image.height).and_then(|(w, h)| Some((u64::try_from(w).ok()?, u64::try_from(h).ok()?)));
    let svg = Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    // Without a requested size or effect, or without the stored size to fit it against, the file goes out untouched; an SVG is drawn at its own size instead.
    let Some((bounds, fx)) = asked(&query).filter(|_| svg || size.is_some()) else {
        return serve_file(&original, path, versioned);
    };
    let quality = quality(&query);
    let cache = storage::disk("local")?;
    let stem = stem(&Image::cache_tag(image), bounds, quality, &fx);
    if let Some(key) = find(&cache, &stem).await? {
        return serve_fitted(&cache, &key, &stem, versioned);
    }
    let decoding = laravel::resolve::<Decoding>().await?;
    // One decode per cached file: the requests for the same image wait for the first one, then find it cached.
    let turn = decoding.turns.lock().unwrap_or_else(PoisonError::into_inner).entry(stem.clone()).or_default().clone();
    let held = turn.lock().await;
    let made: laravel::Result<String> = async {
        if let Some(key) = find(&cache, &stem).await? {
            return Ok(key);
        }
        let bytes = original.get(path).await?;
        let _slot = decoding.slots.acquire().await.expect("the decoder semaphore is never closed");
        let (out, ext) = tokio::task::spawn_blocking(move || encode(&bytes, svg, size, bounds, quality, &fx)).await??;
        let key = format!("{stem}.{ext}");
        cache.put(&key, out).await?;
        Ok(key)
    }
    .await;
    drop(held);
    decoding.turns.lock().unwrap_or_else(PoisonError::into_inner).remove(&stem);
    serve_fitted(&cache, &made?, &stem, versioned)
}

/// The decodes under way: the requests for one image share its turn, and the slots bound how many run at once.
struct Decoding {
    /// The files being decoded, by cache stem.
    turns: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// At most this many decodes at once, so that a page of new posters leaves cores to the rest of the API.
    slots: Semaphore,
}

#[singleton]
async fn decoding() -> laravel::Result<Decoding> {
    Ok(Decoding { turns: Mutex::default(), slots: Semaphore::new(4) })
}

pub(crate) const IMMUTABLE: &str = "public, max-age=31536000, immutable";

pub(crate) fn serve_file(disk: &Disk, path: &str, versioned: bool) -> laravel::Result<Response> {
    let mut response = disk.response(path)?.into_response();
    let control = if versioned { IMMUTABLE } else { "public, max-age=31536000" };
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static(control));
    Ok(response)
}

pub(crate) fn serve_fitted(cache: &Disk, key: &str, stem: &str, versioned: bool) -> laravel::Result<Response> {
    let mut response = serve_file(cache, key, versioned)?;
    response.headers_mut().insert(header::ETAG, HeaderValue::try_from(etag(stem))?);
    Ok(response)
}
