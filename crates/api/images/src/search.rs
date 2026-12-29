use laravel::prelude::*;
use laravel::storage;
use laravel::str::Uuid;
use laravel::stream::TryStreamExt;

use larafin_db::{Channel, Image, Program};
use larafin_images::{cover, guide_disk};

use crate::query::ImageQuery;
use crate::serve::{serve, serve_file};

/// A library's primary image is its cover; anything else of a library, and any other id, is the channel logo's lookup.
pub(crate) async fn library_or_logo(id: Uuid, kind: &str, query: ImageQuery) -> laravel::Result<Response> {
    match cover(id).await? {
        Some(image) if kind == "Primary" => serve(&[Image { kind: kind.into(), ..image }], kind, 0, query).await,
        _ => channel_logo(id, kind).await,
    }
}

/// A chapter's image made by `ExtractChapterImages`, from the local disk; 404 while there is none.
pub(crate) async fn chapter(id: Uuid, index: usize) -> laravel::Result<Response> {
    let disk = storage::disk("local")?;
    let key = format!("chapters/{}/{index}.jpg", id.simple());
    if !disk.exists(&key).await? {
        return Err(laravel::abort(404));
    }
    serve_file(&disk, &key, false)
}

/// A channel's logo or a programme's guide icon: redirected when it is a web address, else read from the guide's disk.
async fn channel_logo(id: Uuid, kind: &str) -> laravel::Result<Response> {
    let logo = match Channel::find(id).await? {
        Some(channel) => channel.logo.filter(|_| kind == "Primary"),
        None => Program::find(id).await?.and_then(|p| match kind {
            "Primary" => p.image_url,
            "Thumb" => p.thumb_image_url,
            "Backdrop" => p.backdrop_image_url,
            "Logo" => p.logo_image_url,
            _ => None,
        }),
    };
    let logo = logo.or_abort(404)?;
    if logo.starts_with("http://") || logo.starts_with("https://") {
        return Ok(Redirect::to(logo).into_response());
    }
    serve_file(&storage::disk(guide_disk(&logo))?, logo.trim_start_matches('/'), false)
}

/// `GET /genres/{name}/images/{type}/{index?}`, and studios and music genres alike: the files Jellyfin keeps by name under `metadata/<folder>/<name>/`.
pub(crate) async fn named(folder: &str, name: &str, kind: &str, index: usize, query: ImageQuery) -> laravel::Result<Response> {
    // The folder is Jellyfin's, from the name: a path separator or a bare `..` leaves nothing to look up.
    let name = larafin_db::name_id::folder(name);
    if name.is_empty() {
        return Err(laravel::abort(404));
    }
    let kind = kind.to_ascii_lowercase();
    let mut paths: Vec<String> = storage::disk("local")?.files(&format!("metadata/{folder}/{name}")).try_collect().await.unwrap_or_default();
    paths.sort();
    // Jellyfin's file names per type: a primary is poster (or folder, the legacy one), numbered past the first.
    let bases: Vec<&str> = match kind.as_str() {
        "primary" => vec!["poster", "folder"],
        "art" => vec!["clearart"],
        "boxrear" => vec!["back"],
        _ => vec![kind.as_str()],
    };
    let images: Vec<Image> = paths.into_iter()
        .filter(|p| {
            let stem = p.rsplit('/').next().unwrap_or_default().split('.').next().unwrap_or_default().to_ascii_lowercase();
            bases.iter().any(|b| stem == *b || stem.strip_prefix(b).is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())))
        })
        .map(|path| Image { kind: kind.clone(), disk: "local".into(), path, ..Default::default() })
        .collect();
    serve(&images, &kind, index, query).await
}
