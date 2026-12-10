//! Item and person images: the stored file as is, or a JPEG fitted to the requested box and cached on `local`.

use http::{HeaderValue, header};
use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use base64::Engine;
use laravel::config::Section;
use laravel::http::NoContent;
use crate::openapi::UseApi;
use laravel::prelude::*;
use laravel::storage::{self, Disk};
use laravel::str::Uuid;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use tokio::sync::Semaphore;

use crate::config::server::Server;
use crate::jellyfin::api::dashboard;

use crate::jellyfin::{media, resources};
use crate::models::{Channel, Image, Item, LazyJson, Person, Program, User};
use crate::policies::AdminPolicy;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImageQuery {
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
    pub fill_width: Option<u32>,
    pub fill_height: Option<u32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    #[default = 90]
    pub quality: u32,
    /// The image's `image_tag`: the URL changes with the image, so the answer can be cached for good.
    pub tag: Option<String>,
}

/// `GET /items/{id}/images/{type}/{index?}`: clients load images without a token.
pub async fn item(Params((id, kind, index)): Params<(String, String, Option<usize>)>, Query(query): Query<ImageQuery>, request: Request) -> laravel::Result<UseApi<Response, media::Image>> {
    if let Some(hit) = cached(&query, &request).await? {
        return Ok(hit.into());
    }
    let id = resources::parse_id(&id).or_abort(404)?;
    if kind == "Chapter" {
        return chapter(id, index.unwrap_or(0)).await.map(Into::into);
    }
    // Clients ask for a person's portrait here too, by the person's id.
    let images = match Item::find(id).await? {
        Some(item) => item.images,
        None => match Person::find(id).await? {
            Some(person) => person.images.map(LazyJson::from),
            None => return library_or_logo(id, &kind, query).await.map(Into::into),
        },
    };
    serve(images.as_deref().map_or(&[], Vec::as_slice), &kind, index.unwrap_or(0), query).await.map(Into::into)
}

/// A library's primary image is its cover; anything else of a library, and any other id, is the channel logo's lookup.
async fn library_or_logo(id: Uuid, kind: &str, query: ImageQuery) -> laravel::Result<Response> {
    match cover(id).await? {
        Some(image) if kind == "Primary" => serve(&[Image { kind: kind.into(), ..image }], kind, 0, query).await,
        _ => channel_logo(id, kind).await,
    }
}

/// A library's cover: the backdrop, else the thumb, else the primary of its newest item that has one; extras are not items of the library.
// shortcut: only the 20 newest imaged items are looked at, enough as nearly every one has a primary.
pub(crate) async fn cover(library: Uuid) -> laravel::Result<Option<Image>> {
    let items = Item::query().filter(Item::library_id.eq(library) & Item::owner_id.is_null() & Item::images.is_not_null()).order_by(Item::created_at.desc()).order_by(Item::id.desc()).limit(20).get().await?;
    Ok(items.into_iter().find_map(|item| {
        let images = item.images?;
        ["Backdrop", "Thumb", "Primary"].into_iter().find_map(|kind| images.iter().find(|i| i.kind == kind).cloned())
    }))
}

/// A chapter's image made by `ExtractChapterImages`, from the local disk; 404 while there is none.
async fn chapter(id: Uuid, index: usize) -> laravel::Result<Response> {
    let disk = storage::disk("local")?;
    let key = format!("chapters/{}/{index}.jpg", id.simple());
    if !disk.exists(&key).await? {
        return Err(laravel::abort(404));
    }
    serve_file(&disk, &key, false)
}

/// A channel's logo or a programme's guide icon: redirected when it is a web address, else read from the media disk.
async fn channel_logo(id: Uuid, kind: &str) -> laravel::Result<Response> {
    let logo = match Channel::find(id).await? {
        Some(channel) => channel.logo,
        None => Program::find(id).await?.and_then(|p| p.image_url),
    };
    let logo = logo.filter(|_| kind == "Primary").or_abort(404)?;
    if logo.starts_with("http://") || logo.starts_with("https://") {
        return Ok(Redirect::to(logo).into_response());
    }
    serve_file(&storage::disk("media")?, logo.trim_start_matches('/'), false)
}

/// `GET /persons/{name}/images/{type}/{index?}`: the same images, from `people.images`.
pub async fn person(Params((name, kind, index)): Params<(String, String, Option<usize>)>, Query(query): Query<ImageQuery>, request: Request) -> laravel::Result<UseApi<Response, media::Image>> {
    if let Some(hit) = cached(&query, &request).await? {
        return Ok(hit.into());
    }
    let person = Person::first_where(Person::name.eq(&name)).await?.or_abort(404)?;
    serve(person.images.as_deref().map_or(&[], Vec::as_slice), &kind, index.unwrap_or(0), query).await.map(Into::into)
}

/// `GET /artists/{name}/images/{type}/{index}`: the image of the music artist item.
pub async fn artist(Params((name, kind, index)): Params<(String, String, usize)>, Query(query): Query<ImageQuery>, request: Request) -> laravel::Result<UseApi<Response, media::Image>> {
    if let Some(hit) = cached(&query, &request).await? {
        return Ok(hit.into());
    }
    let item = Item::first_where(Item::kind.eq("MusicArtist") & Item::name.eq(&name)).await?.or_abort(404)?;
    serve(item.images.as_deref().map_or(&[], Vec::as_slice), &kind, index, query).await.map(Into::into)
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserImageQuery {
    user_id: Option<String>,
}

type SizedPath = (String, String, usize, String, String, u32, u32, String, String);

/// `GET /items/{id}/images/{type}/{index}/{tag}/{format}/{max_width}/{max_height}/{percent_played}/{unplayed_count}`: the old form, sizes in the path.
pub async fn item_sized(Params((id, kind, index, tag, _, max_width, max_height, _, _)): Params<SizedPath>, request: Request) -> laravel::Result<UseApi<Response, media::Image>> {
    let query = ImageQuery { max_width: Some(max_width), max_height: Some(max_height), fill_width: None, fill_height: None, width: None, height: None, quality: 90, tag: Some(tag) };
    item(Params((id, kind, Some(index))), Query(query), request).await
}

/// What never exists here: genre and studio artwork, channels, subtitle providers.
pub async fn none() -> UseApi<StatusCode, media::Image> {
    StatusCode::NOT_FOUND.into()
}

/// The user an avatar request is about: the one named, else the caller; another user's needs an admin.
async fn avatar_owner(me: User, user_id: Option<String>) -> laravel::Result<User> {
    me.authorize(AdminPolicy::edit_preferences, ()).await?;
    let Some(id) = user_id.as_deref().and_then(resources::parse_id).filter(|id| *id != me.id) else { return Ok(me) };
    me.authorize(AdminPolicy::manage, ()).await?;
    User::find(id).await?.or_abort(404)
}

/// `GET /user_image?user_id=`
pub async fn user_show(Query(target): Query<UserImageQuery>, Query(query): Query<ImageQuery>) -> laravel::Result<UseApi<Response, media::Image>> {
    let user = User::find(target.user_id.as_deref().and_then(resources::parse_id).or_abort(404)?).await?.or_abort(404)?;
    serve(&[user.image.as_ref().map(|i| i.value().clone()).or_abort(404)?], "Primary", 0, query).await.map(Into::into)
}

/// `POST /user_image?user_id=`: the body is the picture in base64.
pub async fn user_store(Authenticated(me): Authenticated<User>, Query(target): Query<UserImageQuery>, UseApi(body, _): UseApi<laravel::axum::body::Bytes, media::Base64Image>) -> laravel::Result<NoContent> {
    let mut user = avatar_owner(me, target.user_id).await?;
    let entry = store(&body, "Primary", &format!("user-{}", user.id.simple())).await?;
    if let Some(old) = user.image.as_ref() {
        forget(old.value()).await?;
    }
    user.update().image(Some(LazyJson::from(entry))).await?;
    crate::jellyfin::auth::forget();
    Ok(NoContent)
}

/// `DELETE /user_image?user_id=`
pub async fn user_destroy(Authenticated(me): Authenticated<User>, Query(target): Query<UserImageQuery>) -> laravel::Result<NoContent> {
    let mut user = avatar_owner(me, target.user_id).await?;
    if let Some(old) = user.image.as_ref() {
        forget(old.value()).await?;
    }
    user.update().image(None::<LazyJson<Image>>).await?;
    crate::jellyfin::auth::forget();
    Ok(NoContent)
}

/// `GET /branding/splashscreen`
pub async fn splash_show(server: Section<Server>, Query(query): Query<ImageQuery>) -> laravel::Result<UseApi<Response, media::Image>> {
    let entry = resources::as_image(&dashboard::section("splashscreen", &server).await?).or_abort(404)?;
    serve(&[entry], "Splashscreen", 0, query).await.map(Into::into)
}

/// `POST /branding/splashscreen`
pub async fn splash_store(Authenticated(me): Authenticated<User>, server: Section<Server>, UseApi(body, _): UseApi<laravel::axum::body::Bytes, media::Base64Image>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let entry = store(&body, "Splashscreen", "branding").await?;
    if let Some(old) = resources::as_image(&dashboard::section("splashscreen", &server).await?) {
        forget(&old).await?;
    }
    dashboard::save("splashscreen", &serde_json::to_value(&entry)?).await?;
    Ok(NoContent)
}

/// `DELETE /branding/splashscreen`
pub async fn splash_destroy(Authenticated(me): Authenticated<User>, server: Section<Server>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::manage, ()).await?;
    if let Some(old) = resources::as_image(&dashboard::section("splashscreen", &server).await?) {
        forget(&old).await?;
    }
    dashboard::save("splashscreen", &serde_json::Value::Object(Default::default())).await?;
    Ok(NoContent)
}

/// Decodes a base64 picture, as jellyfin-web sends it, onto `local`; returns its image entry.
pub(crate) async fn store(body: &[u8], kind: &str, name: &str) -> laravel::Result<Image> {
    let text: Vec<u8> = body.iter().copied().filter(|b| !b.is_ascii_whitespace()).collect();
    let bytes = base64::engine::general_purpose::STANDARD.decode(text).map_err(|_| laravel::abort(400))?;
    store_bytes(bytes, kind, name).await
}

/// A picture's bytes onto `local`, as an image entry.
pub(crate) async fn store_bytes(bytes: Vec<u8>, kind: &str, name: &str) -> laravel::Result<Image> {
    let format = image::guess_format(&bytes).map_err(|_| laravel::abort(400))?;
    let (width, height) = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format).into_dimensions().map_err(|_| laravel::abort(400))?;
    let now = laravel::now().timestamp().as_second();
    let path = format!("images/uploads/{name}-{kind}-{now}.{}", format.extensions_str()[0]);
    storage::disk("local")?.put(&path, bytes).await?;
    let mut image = Image { kind: kind.into(), disk: "local".into(), path, blurhash: None, width: Some(width.into()), height: Some(height.into()), modified: Some(now), tag: None };
    image.stamp();
    Ok(image)
}

/// Deletes the file of an uploaded image; scanned images are not ours to remove.
pub(crate) async fn forget(image: &Image) -> laravel::Result<()> {
    if image.disk == "local" && image.path.starts_with("images/uploads/") {
        storage::disk("local")?.delete(&image.path).await?;
    }
    Ok(())
}

pub async fn serve(images: &[Image], kind: &str, index: usize, query: ImageQuery) -> laravel::Result<Response> {
    let image = images.iter().filter(|i| i.kind == kind).nth(index).or_abort(404)?;
    let versioned = query.tag.is_some();
    let original = storage::disk(&image.disk)?;
    let path = image.path.as_str();
    // A file gone from the media share since the scan is a missing image, not a server fault.
    original.exists(path).await?.then_some(()).or_abort(404)?;
    let size = image.width.zip(image.height).and_then(|(w, h)| Some((u64::try_from(w).ok()?, u64::try_from(h).ok()?)));
    // Without a requested size, or without the stored size to fit it against, the file goes out untouched.
    let (Some(size), Some(bounds)) = (size, bounds(&query)) else {
        return serve_file(&original, path, versioned);
    };
    let quality = quality(&query);
    let cache = storage::disk("local")?;
    let stem = stem(&resources::image_tag(&image), bounds, quality);
    if let Some(key) = find(&cache, &stem).await? {
        return serve_fitted(&cache, &key, &stem, versioned);
    }
    // One decode per cached file: the requests for the same image wait for the first one, then find it cached.
    let turn = DECODING.lock().unwrap_or_else(PoisonError::into_inner).entry(stem.clone()).or_default().clone();
    let held = turn.lock().await;
    let made: laravel::Result<String> = async {
        if let Some(key) = find(&cache, &stem).await? {
            return Ok(key);
        }
        let bytes = original.get(path).await?;
        let _slot = DECODERS.acquire().await.expect("the decoder semaphore is never closed");
        let (w, h) = fit(size, bounds);
        let (out, alpha) = tokio::task::spawn_blocking(move || encode(&bytes, w, h, quality)).await??;
        let key = format!("{stem}.{}", if alpha { "png" } else { "jpg" });
        cache.put(&key, out).await?;
        Ok(key)
    }
    .await;
    drop(held);
    DECODING.lock().unwrap_or_else(PoisonError::into_inner).remove(&stem);
    serve_fitted(&cache, &made?, &stem, versioned)
}

/// The files being decoded, by cache stem.
static DECODING: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = LazyLock::new(Mutex::default);
/// At most this many decodes at once, so that a page of new posters leaves cores to the rest of the API.
static DECODERS: Semaphore = Semaphore::const_new(4);

/// A resized image already cached, found from the URL's `tag` alone: neither the database nor the media share is read.
/// A client that already holds the file, as its `ETag` says, gets a `304` without even that lookup.
async fn cached(query: &ImageQuery, request: &Request) -> laravel::Result<Option<Response>> {
    let tag = query.tag.as_deref().filter(|t| t.len() == 32 && t.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    let (Some(tag), Some(bounds)) = (tag, bounds(query)) else { return Ok(None) };
    let stem = stem(tag, bounds, quality(query));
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

async fn find(cache: &Disk, stem: &str) -> laravel::Result<Option<String>> {
    for key in [format!("{stem}.jpg"), format!("{stem}.png")] {
        if cache.exists(&key).await? {
            return Ok(Some(key));
        }
    }
    Ok(None)
}

/// The cache file of an image fitted to a box, named from the box asked for so that the URL alone finds it.
/// The folder changes with the encoding, so that files an older encoder made are never served again.
fn stem(tag: &str, (bw, bh): (Option<u32>, Option<u32>), quality: u8) -> String {
    format!("images/resized/{tag}-box{}x{}-q{quality}", bw.unwrap_or(0), bh.unwrap_or(0))
}

/// A resized file never changes under its name, so the name is its tag.
fn etag(stem: &str) -> String {
    format!("\"{}\"", stem.rsplit('/').next().unwrap_or(stem))
}

fn quality(query: &ImageQuery) -> u8 {
    query.quality.clamp(1, 100) as u8
}

/// The requested box, the smallest width and height asked for; `None` when no size was asked.
fn bounds(query: &ImageQuery) -> Option<(Option<u32>, Option<u32>)> {
    let min = |sizes: [Option<u32>; 3]| sizes.into_iter().flatten().min();
    let bounds = (min([query.max_width, query.width, query.fill_width]), min([query.max_height, query.height, query.fill_height]));
    (bounds != (None, None)).then_some(bounds)
}

/// The size that fits the box, keeping the ratio and never enlarging.
fn fit((w0, h0): (u64, u64), (bw, bh): (Option<u32>, Option<u32>)) -> (u32, u32) {
    let limit = |b: Option<u32>| b.map_or(f64::INFINITY, f64::from);
    let scale = (limit(bw) / w0 as f64).min(limit(bh) / h0 as f64).min(1.0);
    ((w0 as f64 * scale).round().max(1.0) as u32, (h0 as f64 * scale).round().max(1.0) as u32)
}

/// Decodes and shrinks on a blocking thread; a transparent image (a logo) stays PNG, the rest goes out as JPEG.
fn encode(bytes: &[u8], w: u32, h: u32, quality: u8) -> laravel::Result<(Vec<u8>, bool)> {
    let img = image::load_from_memory(bytes)?.resize_exact(w, h, FilterType::Triangle);
    let mut out = Vec::new();
    if img.color().has_alpha() {
        img.into_rgba8().write_with_encoder(PngEncoder::new(&mut out))?;
        return Ok((out, true));
    }
    // Baseline 4:2:0 with optimised tables decodes fastest in Chromium: a third faster than 4:4:4, twice as fast as progressive or WebP.
    let mut encoder = Encoder::new(&mut out, quality);
    encoder.set_sampling_factor(SamplingFactor::R_4_2_0);
    encoder.set_optimized_huffman_tables(true);
    encoder.encode(img.into_rgb8().as_raw(), u16::try_from(w)?, u16::try_from(h)?, ColorType::Rgb)?;
    Ok((out, false))
}

const IMMUTABLE: &str = "public, max-age=31536000, immutable";

fn serve_file(disk: &Disk, path: &str, versioned: bool) -> laravel::Result<Response> {
    let mut response = disk.response(path)?.into_response();
    let control = if versioned { IMMUTABLE } else { "public, max-age=31536000" };
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static(control));
    Ok(response)
}

fn serve_fitted(cache: &Disk, key: &str, stem: &str, versioned: bool) -> laravel::Result<Response> {
    let mut response = serve_file(cache, key, versioned)?;
    response.headers_mut().insert(header::ETAG, HeaderValue::try_from(etag(stem))?);
    Ok(response)
}
