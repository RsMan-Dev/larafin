//! Item and person images: the stored file as is, or a JPEG fitted to the requested box and cached on `local`.

use http::{HeaderValue, header};
use image::codecs::png::PngEncoder;
use image::codecs::webp::WebPEncoder;
use image::imageops::{self, FilterType};
use image::{DynamicImage, Rgba, RgbaImage};
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use resvg::{tiny_skia, usvg};
use base64::Engine;
use sha2::{Digest, Sha256};
use laravel::config::Section;
use laravel::http::NoContent;
use crate::openapi::UseApi;
use crate::prelude::*;
use laravel::storage::{self, Disk};
use laravel::stream::TryStreamExt;
use laravel::str::Uuid;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use tokio::sync::Semaphore;

use crate::config::server::Server;
use crate::jellyfin::api::dashboard;
use laravel::auth::RequestGuard;
use crate::jellyfin::auth::DeviceTokens;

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
    /// `png`, `webp` or `jpg`; another value keeps the default (PNG when transparent, else JPEG).
    pub format: Option<String>,
    /// The share of the item played, in percent: a bar along the bottom edge.
    pub percent_played: Option<f64>,
    /// Unplayed episodes: a count badge in the top right corner.
    pub unplayed_count: Option<u32>,
    /// A radius of blur, in pixels.
    pub blur: Option<u32>,
    /// A `#rrggbb` or `#aarrggbb` colour behind the picture.
    pub background_color: Option<String>,
    /// The opacity of the shade over the picture, 0.4 when not a number; absent, no shade.
    pub foreground_layer: Option<String>,
    /// The image's position of its type, when the path has none.
    pub image_index: Option<usize>,
}

/// `GET /items/{id}/images/{type}/{index?}`: clients load images without a token.
pub async fn item(Params((id, kind, index)): Params<(String, String, Option<usize>)>, Query(query): Query<ImageQuery>, request: Request) -> laravel::Result<UseApi<Response, media::Image>> {
    if let Some(hit) = cached(&query, &request).await? {
        return Ok(hit.into());
    }
    let id = resources::parse_id(&id).or_abort(404)?;
    let index = index.or(query.image_index).unwrap_or(0);
    if kind == "Chapter" {
        return chapter(id, index).await.map(Into::into);
    }
    // Clients ask for a person's portrait here too, by the person's id.
    let images = match Item::find(id).await? {
        Some(item) => item.images,
        None => match Person::find(id).await? {
            Some(person) => person.images.map(LazyJson::from),
            None => return library_or_logo(id, &kind, query).await.map(Into::into),
        },
    };
    serve(images.as_deref().map_or(&[], Vec::as_slice), &kind, index, query).await.map(Into::into)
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

/// The disk of a guide image's stored path: the downloads of the local cache, else the media disk.
pub(crate) fn guide_disk(path: &str) -> &'static str {
    if path.starts_with("images/uploads/") { "local" } else { "media" }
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

/// `GET /persons/{name}/images/{type}/{index?}`: the same images, from `people.images`.
pub async fn person(Params((name, kind, index)): Params<(String, String, Option<usize>)>, Query(query): Query<ImageQuery>, request: Request) -> laravel::Result<UseApi<Response, media::Image>> {
    if let Some(hit) = cached(&query, &request).await? {
        return Ok(hit.into());
    }
    let person = Person::first_where(Person::name.eq(&name)).await?.or_abort(404)?;
    serve(person.images.as_deref().map_or(&[], Vec::as_slice), &kind, index.or(query.image_index).unwrap_or(0), query).await.map(Into::into)
}

/// `GET /genres/{name}/images/{type}/{index?}`, and studios and music genres alike: the files Jellyfin keeps by name under `metadata/<folder>/<name>/`.
pub async fn named(folder: &str, name: &str, kind: &str, index: usize, query: ImageQuery) -> laravel::Result<Response> {
    // The folder is Jellyfin's, from the name: a path separator or a bare `..` leaves nothing to look up.
    let name = crate::models::name_id::folder(name);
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

/// `GET /genres/{name}/images/{type}/{index?}`: the genre's images under `metadata/Genre`.
pub async fn genre(Params((name, kind, index)): Params<(String, String, Option<usize>)>, Query(query): Query<ImageQuery>) -> laravel::Result<UseApi<Response, media::Image>> {
    let index = index.or(query.image_index).unwrap_or(0);
    named("Genre", &name, &kind, index, query).await.map(Into::into)
}

/// `GET /studios/{name}/images/{type}/{index?}`: the studio's images under `metadata/Studio`.
pub async fn studio(Params((name, kind, index)): Params<(String, String, Option<usize>)>, Query(query): Query<ImageQuery>) -> laravel::Result<UseApi<Response, media::Image>> {
    let index = index.or(query.image_index).unwrap_or(0);
    named("Studio", &name, &kind, index, query).await.map(Into::into)
}

/// `GET /musicgenres/{name}/images/{type}/{index?}`: the music genre's images under `metadata/MusicGenre`.
pub async fn music_genre(Params((name, kind, index)): Params<(String, String, Option<usize>)>, Query(query): Query<ImageQuery>) -> laravel::Result<UseApi<Response, media::Image>> {
    let index = index.or(query.image_index).unwrap_or(0);
    named("MusicGenre", &name, &kind, index, query).await.map(Into::into)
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
pub async fn item_sized(Params((id, kind, index, tag, format, max_width, max_height, percent, unplayed)): Params<SizedPath>, request: Request) -> laravel::Result<UseApi<Response, media::Image>> {
    let query = ImageQuery {
        max_width: Some(max_width), max_height: Some(max_height), fill_width: None, fill_height: None, width: None, height: None, quality: 90, tag: Some(tag),
        format: Some(format), percent_played: percent.parse().ok(), unplayed_count: unplayed.parse().ok(), blur: None, background_color: None, foreground_layer: None, image_index: None,
    };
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

/// `GET /user_image?user_id=`: without `user_id`, the caller's avatar; anonymous and without one, a 400 as Jellyfin.
pub async fn user_show(Query(target): Query<UserImageQuery>, Query(query): Query<ImageQuery>, request: Request) -> laravel::Result<UseApi<Response, media::Image>> {
    let id = match target.user_id.as_deref() {
        Some(id) => resources::parse_id(id).or_abort(404)?,
        None => DeviceTokens.user(&request).await?.or_abort(400)?.id,
    };
    let user = User::find(id).await?.or_abort(404)?;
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
    let mut image = Image { kind: kind.into(), disk: "local".into(), path, blurhash: None, width: Some(width.into()), height: Some(height.into()), modified: Some(now), tag: None, extracted: false };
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
    let svg = Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case("svg"));
    // Without a requested size or effect, or without the stored size to fit it against, the file goes out untouched; an SVG is drawn at its own size instead.
    let Some((bounds, fx)) = asked(&query).filter(|_| svg || size.is_some()) else {
        return serve_file(&original, path, versioned);
    };
    let quality = quality(&query);
    let cache = storage::disk("local")?;
    let stem = stem(&resources::image_tag(image), bounds, quality, &fx);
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
        let (out, ext) = tokio::task::spawn_blocking(move || encode(&bytes, svg, size, bounds, quality, &fx)).await??;
        let key = format!("{stem}.{ext}");
        cache.put(&key, out).await?;
        Ok(key)
    }
    .await;
    drop(held);
    DECODING.lock().unwrap_or_else(PoisonError::into_inner).remove(&stem);
    serve_fitted(&cache, &made?, &stem, versioned)
}

/// The longest side an SVG is drawn at.
const SVG_SIDE: u32 = 2000;
/// The files being decoded, by cache stem.
static DECODING: LazyLock<Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>> = LazyLock::new(Mutex::default);
/// At most this many decodes at once, so that a page of new posters leaves cores to the rest of the API.
static DECODERS: Semaphore = Semaphore::const_new(4);

/// A resized image already cached, found from the URL's `tag` alone: neither the database nor the media share is read.
/// A client that already holds the file, as its `ETag` says, gets a `304` without even that lookup.
async fn cached(query: &ImageQuery, request: &Request) -> laravel::Result<Option<Response>> {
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

async fn find(cache: &Disk, stem: &str) -> laravel::Result<Option<String>> {
    for key in ["jpg", "png", "webp"].map(|ext| format!("{stem}.{ext}")) {
        if cache.exists(&key).await? {
            return Ok(Some(key));
        }
    }
    Ok(None)
}

/// The cache file of an image fitted to a box, named from the box asked for so that the URL alone finds it.
/// The folder changes with the encoding, so that files an older encoder made are never served again.
fn stem(tag: &str, (bw, bh): (Option<u32>, Option<u32>), quality: u8, fx: &Effects) -> String {
    format!("images/resized/{tag}-box{}x{}-q{quality}{}", bw.unwrap_or(0), bh.unwrap_or(0), fx.key())
}

/// A resized file never changes under its name, so the name is its tag.
fn etag(stem: &str) -> String {
    format!("\"{}\"", stem.rsplit('/').next().unwrap_or(stem))
}

fn quality(query: &ImageQuery) -> u8 {
    query.quality.clamp(1, 100) as u8
}

/// The box a picture must fit in, each side optional.
type Bounds = (Option<u32>, Option<u32>);

/// What a request asks of the picture: the box to fit in, the smallest width and height asked for, and the effects.
/// `None` when it asks for neither a size nor an effect.
fn asked(query: &ImageQuery) -> Option<(Bounds, Effects)> {
    let min = |sizes: [Option<u32>; 3]| sizes.into_iter().flatten().min();
    let bounds = (min([query.max_width, query.width, query.fill_width]), min([query.max_height, query.height, query.fill_height]));
    let fx = Effects::of(query);
    (bounds != (None, None) || fx != Effects::default()).then_some((bounds, fx))
}

/// Jellyfin's processing options: the format, the blur, the background, the shade, and the played and unplayed badges.
#[derive(Clone, Debug, Default, PartialEq)]
struct Effects {
    format: Option<&'static str>,
    blur: u32,
    background: Option<[u8; 4]>,
    shade: Option<f64>,
    percent: f64,
    unplayed: Option<u32>,
}

impl Effects {
    fn of(query: &ImageQuery) -> Self {
        Self {
            format: match query.format.as_deref().map(str::to_ascii_lowercase).as_deref() {
                Some("png") => Some("png"),
                Some("webp") => Some("webp"),
                Some("jpg" | "jpeg") => Some("jpg"),
                _ => None,
            },
            blur: query.blur.unwrap_or(0),
            background: given(&query.background_color).and_then(hex),
            shade: given(&query.foreground_layer).map(|layer| layer.parse().unwrap_or(0.4)),
            percent: query.percent_played.unwrap_or(0.0),
            unplayed: query.unplayed_count,
        }
    }

    /// Names the cache file of these effects, empty for a plain resize so that its name stays.
    fn key(&self) -> String {
        if *self == Self::default() {
            return String::new();
        }
        hex::encode(&Sha256::digest(format!("{self:?}"))[..8])
    }
}

fn given(text: &Option<String>) -> Option<&str> {
    text.as_deref().map(str::trim).filter(|t| !t.is_empty())
}

/// `#rrggbb` or `#aarrggbb`, as Skia reads a colour; another spelling is ignored.
// shortcut: colour names are not read, only the hexadecimal forms, as jellyfin-web sends them.
fn hex(text: &str) -> Option<[u8; 4]> {
    let digits = text.strip_prefix('#')?;
    let value = u32::from_str_radix(digits, 16).ok()?;
    match digits.len() {
        6 => Some([(value >> 16) as u8, (value >> 8) as u8, value as u8, 255]),
        8 => Some([(value >> 16) as u8, (value >> 8) as u8, value as u8, (value >> 24) as u8]),
        _ => None,
    }
}

/// The size that fits the box, keeping the ratio and never enlarging.
fn fit((w0, h0): (u64, u64), (bw, bh): (Option<u32>, Option<u32>)) -> (u32, u32) {
    let limit = |b: Option<u32>| b.map_or(f64::INFINITY, f64::from);
    let scale = (limit(bw) / w0 as f64).min(limit(bh) / h0 as f64).min(1.0);
    ((w0 as f64 * scale).round().max(1.0) as u32, (h0 as f64 * scale).round().max(1.0) as u32)
}

/// Decodes and shrinks on a blocking thread, then paints the effects; a transparent image (a logo) stays PNG, the rest goes out as JPEG.
fn encode(bytes: &[u8], svg: bool, size: Option<(u64, u64)>, bounds: (Option<u32>, Option<u32>), quality: u8, fx: &Effects) -> laravel::Result<(Vec<u8>, &'static str)> {
    let picture = if svg {
        let tree = usvg::Tree::from_data(bytes, &usvg::Options::default(), &usvg::Resolvers::default())?;
        let intrinsic = size.unwrap_or_else(|| (tree.size().width().ceil() as u64, tree.size().height().ceil() as u64));
        let (w, h) = fit(intrinsic, bounds);
        // An SVG is drawn at most SVG_SIDE px a side, as Jellyfin's SkiaEncoder does.
        let (w, h) = fit((w.into(), h.into()), (Some(SVG_SIDE), Some(SVG_SIDE)));
        DynamicImage::ImageRgba8(rasterize(&tree, w, h))
    } else {
        let (w, h) = fit(size.expect("a raster picture has a stored size"), bounds);
        image::load_from_memory(bytes)?.resize_exact(w, h, FilterType::Triangle)
    };
    let (w, h) = (picture.width(), picture.height());
    let alpha = picture.color().has_alpha() || fx.background.is_some_and(|c| c[3] < 255);
    let img = if *fx == Effects::default() { picture } else { DynamicImage::ImageRgba8(paint(&picture, fx)) };
    let ext = fx.format.unwrap_or(if alpha { "png" } else { "jpg" });
    let mut out = Vec::new();
    match ext {
        "png" => img.into_rgba8().write_with_encoder(PngEncoder::new(&mut out))?,
        // shortcut: the WebP encoder is lossless, so the quality setting does not apply to it.
        "webp" => img.into_rgba8().write_with_encoder(WebPEncoder::new_lossless(&mut out))?,
        _ => {
            // Baseline 4:2:0 with optimised tables decodes fastest in Chromium: a third faster than 4:4:4, twice as fast as progressive or WebP.
            let mut encoder = Encoder::new(&mut out, quality);
            encoder.set_sampling_factor(SamplingFactor::R_4_2_0);
            encoder.set_optimized_huffman_tables(true);
            encoder.encode(img.into_rgb8().as_raw(), u16::try_from(w)?, u16::try_from(h)?, ColorType::Rgb)?;
        }
    }
    Ok((out, ext))
}

/// The SVG drawn at `w` by `h` pixels, transparent where it is, with no text and no system fonts.
fn rasterize(tree: &usvg::Tree, w: u32, h: u32) -> RgbaImage {
    let size = tree.size();
    let mut pixmap = tiny_skia::Pixmap::new(w, h).expect("an SVG is drawn at most SVG_SIDE px a side");
    let scale = tiny_skia::Transform::from_scale(w as f32 / size.width(), h as f32 / size.height());
    resvg::render(tree, scale, &mut pixmap.as_mut());
    RgbaImage::from_raw(w, h, pixmap.take_demultiplied()).expect("the pixmap holds w by h pixels")
}

/// Jellyfin's overlay: the picture on its background, blurred, shaded, then the unplayed badge and the played bar.
fn paint(picture: &DynamicImage, fx: &Effects) -> RgbaImage {
    let (w, h) = (picture.width(), picture.height());
    let mut canvas = RgbaImage::from_pixel(w, h, Rgba(fx.background.unwrap_or([0; 4])));
    let mut layer = picture.to_rgba8();
    if fx.blur > 0 {
        layer = imageops::blur(&layer, fx.blur as f32);
    }
    imageops::overlay(&mut canvas, &layer, 0, 0);
    if let Some(opacity) = fx.shade {
        for pixel in canvas.pixels_mut() {
            for channel in &mut pixel.0[..3] {
                *channel = (f64::from(*channel) * opacity.clamp(0.0, 1.0)) as u8;
            }
        }
    }
    if let Some(count) = fx.unplayed {
        badge(&mut canvas, count);
    }
    if fx.percent > 0.0 {
        played_bar(&mut canvas, fx.percent);
    }
    canvas
}

/// The bottom 8 rows: a dark track, and the played part in blue, as Jellyfin's `PercentPlayedDrawer`.
fn played_bar(canvas: &mut RgbaImage, percent: f64) {
    let (w, h) = canvas.dimensions();
    let filled = (f64::from(w.saturating_sub(1)) * percent / 100.0) as u32;
    for y in h.saturating_sub(8)..h {
        for x in 0..w {
            let src = if x < filled { [0, 0xa4, 0xdc, 0xff] } else { [0, 0, 0, 0x99] };
            over(canvas.get_pixel_mut(x, y), src);
        }
    }
}

/// A blue disc of radius 20 at 38 pixels from the top right corner, the count in white over it.
// shortcut: the digits come from a 3x5 bitmap font scaled by 3, as no font is shipped; counts over 3 digits overflow the disc.
fn badge(canvas: &mut RgbaImage, count: u32) {
    let (cx, cy) = (i64::from(canvas.width()) - 38, 38);
    for dy in -20i64..=20 {
        for dx in -20i64..=20 {
            if dx * dx + dy * dy <= 400 {
                put(canvas, cx + dx, cy + dy, [0, 0xa4, 0xdc, 0xcc]);
            }
        }
    }
    let text = count.to_string();
    let left = cx - (text.len() as i64 * 12 - 3) / 2;
    for (i, digit) in text.bytes().enumerate() {
        for (row, bits) in DIGITS[usize::from(digit - b'0')].iter().enumerate() {
            for col in 0..3u8 {
                if bits >> (2 - col) & 1 == 1 {
                    for sy in 0..3 {
                        for sx in 0..3 {
                            put(canvas, left + i as i64 * 12 + i64::from(col) * 3 + sx, cy - 7 + row as i64 * 3 + sy, [255; 4]);
                        }
                    }
                }
            }
        }
    }
}

/// The digits 0 to 9, one row per entry, the 3 low bits of each row being the pixels from left to right.
const DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

/// Sets a pixel if it is on the canvas.
fn put(canvas: &mut RgbaImage, x: i64, y: i64, src: [u8; 4]) {
    if let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y))
        && x < canvas.width()
        && y < canvas.height()
    {
        over(canvas.get_pixel_mut(x, y), src);
    }
}

/// Source-over blending of one colour onto a pixel.
fn over(dst: &mut Rgba<u8>, src: [u8; 4]) {
    let a = f32::from(src[3]) / 255.0;
    for c in 0..3 {
        dst.0[c] = (f32::from(src[c]) * a + f32::from(dst.0[c]) * (1.0 - a)).round() as u8;
    }
    dst.0[3] = (f32::from(src[3]) + f32::from(dst.0[3]) * (1.0 - a)).round() as u8;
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
