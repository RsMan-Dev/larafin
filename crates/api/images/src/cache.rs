use http::{HeaderValue, header};
use laravel::prelude::*;
use laravel::storage::{self, Disk};

use crate::effects::Effects;
use crate::query::{ImageQuery, asked, quality};
use crate::serve::{IMMUTABLE, serve_fitted};

/// A resized image already cached, found from the URL's `tag` alone: neither the database nor the media share is read.
/// A client that already holds the file, as its `ETag` says, gets a `304` without even that lookup.
pub(crate) async fn cached(query: &ImageQuery, request: &Request) -> laravel::Result<Option<Response>> {
    let tag = query.tag.as_deref().filter(|t| t.len() == 32 && t.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    let (Some(tag), Some((bounds, fx))) = (tag, asked(query)) else { return Ok(None) };
    let stem = stem(tag, bounds, quality(query), &fx);
    if request.header("if-none-match").is_some_and(|tags| tags.split(',').any(|t| t.trim().trim_start_matches("W/") == etag(&stem))) {
        let mut response = StatusCode::NOT_MODIFIED.into_response();
        response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static(IMMUTABLE));
        response.headers_mut().insert(header::ETAG, HeaderValue::try_from(etag(&stem))?);
        return Ok(Some(response));
    }
    let cache = storage::disk("local")?;
    match find(&cache, &stem).await? {
        Some(key) => serve_fitted(&cache, &key, &stem, true).map(Some),
        None => Ok(None),
    }
}

pub(crate) async fn find(cache: &Disk, stem: &str) -> laravel::Result<Option<String>> {
    for key in ["jpg", "png", "webp"].map(|ext| format!("{stem}.{ext}")) {
        if cache.exists(&key).await? {
            return Ok(Some(key));
        }
    }
    Ok(None)
}

/// The cache file of an image fitted to a box, named from the box asked for so that the URL alone finds it.
/// The folder changes with the encoding, so that files an older encoder made are never served again.
pub(crate) fn stem(tag: &str, (bw, bh): (Option<u32>, Option<u32>), quality: u8, fx: &Effects) -> String {
    format!("images/resized/{tag}-box{}x{}-q{quality}{}", bw.unwrap_or(0), bh.unwrap_or(0), fx.key())
}

/// A resized file never changes under its name, so the name is its tag.
pub(crate) fn etag(stem: &str) -> String {
    format!("\"{}\"", stem.rsplit('/').next().unwrap_or(stem))
}
