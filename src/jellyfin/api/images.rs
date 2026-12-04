//! Item and person images: the stored file as is, or a JPEG fitted to the requested box and cached on `local`.

use http::{HeaderValue, header};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::imageops::FilterType;
use base64::Engine;
use laravel::config::Section;
use laravel::prelude::*;
use laravel::storage::{self, Disk};
use laravel::str::Uuid;
use serde_json::json;

use crate::config::server::Server;
use crate::jellyfin::api::dashboard;

use crate::jellyfin::resources;
use crate::models::{Channel, Image, Item, Person, Program, User};
use crate::policies::AdminPolicy;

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
        None => match Person::find(id).await? {
            Some(person) => person.images,
            None => return channel_logo(id, &kind).await,
        },
    };
    serve(images.as_deref().map_or(&[], Vec::as_slice), &kind, index.unwrap_or(0), query).await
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
    serve_file(&storage::disk("media")?, logo.trim_start_matches('/'))
}

/// `GET /persons/{name}/images/{type}/{index?}`: the same images, from `people.images`.
pub async fn person(Params((name, kind, index)): Params<(String, String, Option<usize>)>, Query(query): Query<ImageQuery>) -> laravel::Result<Response> {
    let person = Person::first_where(Person::name.eq(&name)).await?.or_abort(404)?;
    serve(person.images.as_deref().map_or(&[], Vec::as_slice), &kind, index.unwrap_or(0), query).await
}

/// `GET /artists/{name}/images/{type}/{index}`: the image of the music artist item.
pub async fn artist(Params((name, kind, index)): Params<(String, String, usize)>, Query(query): Query<ImageQuery>) -> laravel::Result<Response> {
    let item = Item::first_where(Item::kind.eq("MusicArtist") & Item::name.eq(&name)).await?.or_abort(404)?;
    serve(item.images.as_deref().map_or(&[], Vec::as_slice), &kind, index, query).await
}

#[laravel::query]
pub struct UserImageQuery {
    user_id: Option<String>,
}

/// `GET /items/{id}/images/{type}/{index}/{tag}/{format}/{max_width}/{max_height}/{percent_played}/{unplayed_count}`: the old form, sizes in the path.
pub async fn item_sized(Params((id, kind, index, _, _, max_width, max_height, _, _)): Params<(String, String, usize, String, String, u32, u32, String, String)>) -> laravel::Result<Response> {
    let query = ImageQuery { max_width: Some(max_width), max_height: Some(max_height), fill_width: None, fill_height: None, width: None, height: None, quality: 90 };
    item(Params((id, kind, Some(index))), Query(query)).await
}

/// What never exists here: genre and studio artwork, channels, subtitle providers.
pub async fn none() -> StatusCode {
    StatusCode::NOT_FOUND
}

/// The user an avatar request is about: the one named, else the caller; another user's needs an admin.
async fn avatar_owner(me: User, user_id: Option<String>) -> laravel::Result<User> {
    let Some(id) = user_id.as_deref().and_then(resources::parse_id).filter(|id| *id != me.id) else { return Ok(me) };
    me.authorize(AdminPolicy::manage, ()).await?;
    User::find(id).await?.or_abort(404)
}

/// `GET /user_image?user_id=`
pub async fn user_show(Query(target): Query<UserImageQuery>, Query(query): Query<ImageQuery>) -> laravel::Result<Response> {
    let user = User::find(target.user_id.as_deref().and_then(resources::parse_id).or_abort(404)?).await?.or_abort(404)?;
    serve(&[user.image.clone().or_abort(404)?], "Primary", 0, query).await
}

/// `POST /user_image?user_id=`: the body is the picture in base64.
pub async fn user_store(Authenticated(me): Authenticated<User>, Query(target): Query<UserImageQuery>, body: laravel::axum::body::Bytes) -> laravel::Result<StatusCode> {
    let mut user = avatar_owner(me, target.user_id).await?;
    let entry = store(&body, "Primary", &format!("user-{}", user.id.simple())).await?;
    if let Some(old) = user.image.clone() {
        forget(&old).await?;
    }
    user.update().image(Some(entry)).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /user_image?user_id=`
pub async fn user_destroy(Authenticated(me): Authenticated<User>, Query(target): Query<UserImageQuery>) -> laravel::Result<StatusCode> {
    let mut user = avatar_owner(me, target.user_id).await?;
    if let Some(old) = user.image.clone() {
        forget(&old).await?;
    }
    user.update().image(None::<Image>).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /branding/splashscreen`
pub async fn splash_show(server: Section<Server>, Query(query): Query<ImageQuery>) -> laravel::Result<Response> {
    let entry = resources::as_image(&dashboard::section("splashscreen", &server).await?).or_abort(404)?;
    serve(&[entry], "Splashscreen", 0, query).await
}

/// `POST /branding/splashscreen`
pub async fn splash_store(Authenticated(me): Authenticated<User>, server: Section<Server>, body: laravel::axum::body::Bytes) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    let entry = store(&body, "Splashscreen", "branding").await?;
    if let Some(old) = resources::as_image(&dashboard::section("splashscreen", &server).await?) {
        forget(&old).await?;
    }
    dashboard::save("splashscreen", &serde_json::to_value(&entry)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /branding/splashscreen`
pub async fn splash_destroy(Authenticated(me): Authenticated<User>, server: Section<Server>) -> laravel::Result<StatusCode> {
    me.authorize(AdminPolicy::manage, ()).await?;
    if let Some(old) = resources::as_image(&dashboard::section("splashscreen", &server).await?) {
        forget(&old).await?;
    }
    dashboard::save("splashscreen", &json!({})).await?;
    Ok(StatusCode::NO_CONTENT)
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
    Ok(Image { kind: kind.into(), disk: "local".into(), path, blurhash: None, width: Some(width.into()), height: Some(height.into()), modified: Some(now) })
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
    let original = storage::disk(&image.disk)?;
    let path = image.path.as_str();
    // A file gone from the media share since the scan is a missing image, not a server fault.
    original.exists(path).await?.then_some(()).or_abort(404)?;
    let size = image.width.zip(image.height).and_then(|(w, h)| Some((u64::try_from(w).ok()?, u64::try_from(h).ok()?)));
    // Without a requested size, or without the stored size to fit it against, the file goes out untouched.
    let Some((w, h)) = size.and_then(|size| fit(size, &query)) else {
        return serve_file(&original, path);
    };
    let quality = query.quality.clamp(1, 100) as u8;
    let cache = storage::disk("local")?;
    let stem = format!("images/{}-{w}x{h}-{quality}", resources::image_tag(image));
    let (png, jpg) = (format!("{stem}.png"), format!("{stem}.jpg"));
    let key = if cache.exists(&png).await? {
        png
    } else if cache.exists(&jpg).await? {
        jpg
    } else {
        let bytes = original.get(path).await?;
        let (out, alpha) = tokio::task::spawn_blocking(move || encode(&bytes, w, h, quality)).await??;
        let key = if alpha { png } else { jpg };
        cache.put(&key, out).await?;
        key
    };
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

/// Decodes and shrinks on a blocking thread; a transparent image (a logo) stays PNG, the rest goes out as JPEG.
fn encode(bytes: &[u8], w: u32, h: u32, quality: u8) -> image::ImageResult<(Vec<u8>, bool)> {
    let img = image::load_from_memory(bytes)?.resize_exact(w, h, FilterType::Triangle);
    let mut out = Vec::new();
    if img.color().has_alpha() {
        img.into_rgba8().write_with_encoder(PngEncoder::new(&mut out))?;
        return Ok((out, true));
    }
    img.into_rgb8().write_with_encoder(JpegEncoder::new_with_quality(&mut out, quality))?;
    Ok((out, false))
}

fn serve_file(disk: &Disk, path: &str) -> laravel::Result<Response> {
    let mut response = disk.response(path)?.into_response();
    response.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000"));
    Ok(response)
}
