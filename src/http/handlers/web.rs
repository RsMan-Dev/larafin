//! The web interface: Inertia pages signed in with the session guard, reading the Jellyfin API with the session's token.

use std::collections::BTreeMap;
use std::path::Path;

use axum::extract::FromRequestParts;
use serde_json::value::RawValue;

use laravel::auth::{Auth, Authenticated};
use laravel::config::Section;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::invalid;

use crate::config::server::Server;
use crate::config::transcoding::Transcoding;
use crate::hls;
use crate::http::middleware::api_token;
use crate::jellyfin::api::{browse, items, system, users};
use crate::jellyfin::live_tv;
use crate::models::{Channel, Event, Item, Playback, User, UserItem};

#[laravel::input]
#[validate(anyone)]
pub struct Login {
    #[validate(required)]
    name: String,
    // Like Jellyfin, a user may have no password.
    #[schemars(with = "Option<String>")]
    password: Option<Password>,
}

#[laravel::input]
#[validate(anyone)]
pub struct QuickLogin {
    #[validate(required)]
    secret: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct Progress {
    position_seconds: i64,
    #[serde(default)]
    stopped: bool,
}

#[laravel::query]
pub struct SearchQuery {
    // jellyfin-web links to its search page with ?query=
    #[serde(alias = "query")]
    q: Option<String>,
}

#[laravel::query]
pub struct PlayQuery {
    // the item page's "Depuis le début" asks for ?start=0 over the saved position
    start: Option<i32>,
}

/// Until the server has an account, the sign-in pages give way to the setup wizard.
#[laravel::http::middleware]
pub async fn to_wizard(request: Request, next: laravel::http::Next) -> laravel::Result<Response> {
    if ["/web", "/web/login"].contains(&request.path()) && User::query().count().await? == 0 {
        return Ok(Redirect::to("/web/wizard/start").into_response());
    }
    Ok(next.run(request).await)
}

const WIZARD: [(&str, &str); 6] = [("start", "Start"), ("user", "User"), ("library", "Library"), ("settings", "Settings"), ("remoteaccess", "RemoteAccess"), ("finish", "Finish")];

/// One page per wizard step; gone once the server is set up.
pub async fn wizard(server: Section<Server>, Params(step): Params<String>) -> laravel::Result<Page> {
    let Some((_, page)) = WIZARD.iter().find(|(name, _)| *name == step) else { return Err(laravel::abort(404)) };
    if !crate::jellyfin::api::startup::pending(&server).await? {
        return Err(laravel::abort(404));
    }
    Ok(inertia::render(format!("Wizard/{page}"), ()))
}

#[laravel::auth::page(login)]
pub async fn show_login() -> Page {
    inertia::render("Login", ())
}

pub async fn forgot_password() -> Page {
    inertia::render("ForgotPassword", ())
}

/// Imported Jellyfin hashes are upgraded first, so `validate` sees a Laravel hash.
pub async fn login(auth: Auth<User>, form: Valid<Login>) -> laravel::Result<Redirect> {
    let password = form.password.clone().unwrap_or_else(|| "".into());
    if let Some(mut user) = User::first_where(User::name.eq(&form.name)).await? {
        user.upgrade_imported_password(password.as_str()).await?;
    }
    let Some(user) = auth.validate(&form.name, &password).await?.filter(|u| !u.is_disabled) else {
        invalid!(name => "Nom ou mot de passe incorrect.");
    };
    auth.login(&user).await?;
    Ok(Redirect::intended(home, ()))
}

/// Signs the session in with an approved Quick Connect secret, as Jellyfin's login page does.
pub async fn quick_login(auth: Auth<User>, form: Valid<QuickLogin>) -> laravel::Result<Redirect> {
    let Some(user) = crate::jellyfin::api::quick_connect::redeem(&form.secret).await? else {
        invalid!(secret => "Code expiré ou non approuvé.");
    };
    auth.login(&user).await?;
    Ok(Redirect::intended(home, ()))
}

pub async fn logout(auth: Auth<User>, inertia: Inertia, request: Request) -> laravel::Result<Redirect> {
    api_token::revoke(&request).await?;
    auth.logout().await?;
    inertia.clear_history();
    Ok(redirect!(show_login))
}

const DISPLAY: &str = "/DisplayPreferences/usersettings?client=emby";

/// Pages read their data from the Jellyfin API with the session's token; the first ones come with the page.
/// The home page brings the user, their display preferences and their libraries: its sections start from them.
#[laravel::auth::page(home)]
pub async fn home(me: Authenticated<User>, server: Section<Server>) -> laravel::Result<Page> {
    let id = me.0.id.simple().to_string();
    let (user, display, views) = tokio::join!(
        users::show(me.clone(), Params(id.clone()), server.clone()),
        async { system::show_display_preferences(me.clone(), Params("usersettings".into()), query(DISPLAY).await?).await },
        items::user_views(me.clone(), server),
    );
    let preloaded = answers([(format!("/Users/{id}"), answer(user).await), (DISPLAY.into(), answer(display).await), (format!("/Users/{id}/Views"), answer(views).await)]);
    Ok(inertia::render("Home", props! { preloaded => preloaded }))
}

/// A library page, sent with the library and the display preferences its view starts from.
pub async fn library(me: Authenticated<User>, Params(id): Params<Uuid>, server: Section<Server>, request: Request) -> laravel::Result<Page> {
    let (id, me_id) = (id.simple().to_string(), me.0.id.simple().to_string());
    let (library, display) = tokio::join!(
        items::show(me.clone(), Params(id.clone()), server, request),
        async { system::show_display_preferences(me.clone(), Params("usersettings".into()), query(DISPLAY).await?).await },
    );
    let preloaded = answers([(format!("/Users/{me_id}/Items/{id}"), answer(library).await), (DISPLAY.into(), answer(display).await)]);
    Ok(inertia::render("Library", props! { id => id, preloaded => preloaded }))
}

/// The item page, sent with the API's answers to its first calls so it shows without waiting on them.
pub async fn item(me: Authenticated<User>, Params(id): Params<Uuid>, server: Section<Server>, request: Request) -> laravel::Result<Page> {
    let (id, me_id) = (id.simple().to_string(), me.0.id.simple().to_string());
    let similar = format!("/Items/{id}/Similar?limit=12");
    let (detail, related) = tokio::join!(
        items::show(me.clone(), Params(id.clone()), server.clone(), request),
        async { browse::similar(me.clone(), Params(id.clone()), query(&similar).await?, query(&similar).await?, server).await },
    );
    let preloaded = answers([(format!("/Users/{me_id}/Items/{id}"), answer(detail).await), (similar, answer(related).await)]);
    Ok(inertia::render("Item", props! { id => id, preloaded => preloaded }))
}

/// A query string read as the API reads it, so a preloaded answer is the one its URL gives.
async fn query<Q: FromRequestParts<(), Rejection = laravel::Error>>(url: &str) -> laravel::Result<Q> {
    let mut parts = http::Request::get(url).body(()).ok().or_abort(400)?.into_parts().0;
    Q::from_request_parts(&mut parts, &()).await
}

/// The answers a page brings, by the URL the client asks each at.
fn answers<const N: usize>(answers: [(String, Option<Box<RawValue>>); N]) -> BTreeMap<String, Box<RawValue>> {
    answers.into_iter().filter_map(|(url, body)| Some((url, body?))).collect()
}

/// The JSON an API handler answered, or none when it failed: the page then asks for it itself.
async fn answer(response: laravel::Result<impl IntoResponse>) -> Option<Box<RawValue>> {
    let response = response.ok()?.into_response();
    if !response.status().is_success() {
        return None;
    }
    let body = axum::body::to_bytes(response.into_http().into_body(), usize::MAX).await.ok()?;
    RawValue::from_string(String::from_utf8(body.to_vec()).ok()?).ok()
}

pub async fn slideshow(_: Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Page> {
    let item = Item::find(id).await?.or_abort(404)?;
    if item.kind != "Photo" {
        return Err(laravel::abort(404));
    }
    Ok(inertia::render("Slideshow", props! { id => id.simple().to_string() }))
}

/// The book reader: the file is streamed as stored, so only the formats the reader opens are served.
pub async fn reader(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Page> {
    let item = Item::find(id).await?.or_abort(404)?;
    if item.kind != "Book" {
        return Err(laravel::abort(404));
    }
    let format = item.path.as_deref().and_then(|p| Path::new(p).extension()?.to_str()).map(|e| e.to_ascii_lowercase()).filter(|e| ["epub", "pdf", "cbz", "cbr", "cb7", "cbt"].contains(&e.as_str())).or_abort(404)?;
    let position_seconds = UserItem::first_where(UserItem::user_id.eq(user.id) & UserItem::item_id.eq(id)).await?.map_or(0, |r| r.position_seconds);
    let stream = format!("/web/items/{id}/stream");
    Ok(inertia::render("Reader", props! { item, stream, format, position_seconds }))
}

pub async fn search(_: Authenticated<User>, Query(query): Query<SearchQuery>) -> Page {
    inertia::render("Search", props! { q => query.q.unwrap_or_default() })
}

/// The queue and lyrics pages read the playing item client-side, so they take no props.
pub async fn queue(_: Authenticated<User>) -> Page {
    inertia::render("Queue", ())
}

pub async fn lyrics(_: Authenticated<User>) -> Page {
    inertia::render("Lyrics", ())
}

/// The user's Live TV page: one of its six tabs.
pub async fn live_tv(Params(tab): Params<String>) -> laravel::Result<Page> {
    if !["programs", "guide", "channels", "recordings", "schedule", "series"].contains(&tab.as_str()) {
        return Err(laravel::abort(404));
    }
    Ok(inertia::render("LiveTv", props! { tab }))
}

pub async fn preferences_menu() -> Page {
    inertia::render("Preferences", props! { section => Option::<String>::None })
}

pub async fn preferences(Params(section): Params<String>) -> laravel::Result<Page> {
    if !["profile", "display", "home", "playback", "subtitles", "controls", "quickconnect"].contains(&section.as_str()) {
        return Err(laravel::abort(404));
    }
    Ok(inertia::render("Preferences", props! { section => Some(section) }))
}

pub async fn player(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>, Query(query): Query<PlayQuery>) -> laravel::Result<Response> {
    let Some(item) = Item::query().with(Item::media).filter(Item::id.eq(id)).first().await? else {
        // A TV channel plays its live encode; there is no position to resume nor a next item.
        let channel = Channel::find(id).await?.or_abort(404)?;
        let stream = format!("/web/items/{id}/live.m3u8");
        return Ok(inertia::render("Player", props! { item => channel, stream, position_seconds => 0, next => None::<Uuid>, live => true }).into_response());
    };
    if item.kind == "Photo" {
        return Ok(Redirect::to(format!("/web/items/{id}/slideshow")).into_response());
    }
    if item.kind == "Book" {
        return Ok(Redirect::to(format!("/web/items/{id}/read")).into_response());
    }
    item.media_data().or_abort(404)?;
    let saved = UserItem::first_where(UserItem::user_id.eq(user.id) & UserItem::item_id.eq(id)).await?.map_or(0, |r| r.position_seconds);
    let position_seconds = query.start.unwrap_or(saved);
    let next = match (item.kind.as_str(), item.series_id) {
        ("Episode", Some(series)) => Item::query()
            .filter(Item::series_id.eq(series) & Item::kind.eq("Episode") & (Item::parent_index_number.gt(item.parent_index_number.unwrap_or(0)) | (Item::parent_index_number.eq(item.parent_index_number.unwrap_or(0)) & Item::index_number.gt(item.index_number.unwrap_or(0)))))
            .order_by(Item::parent_index_number)
            .order_by(Item::index_number)
            .first()
            .await?
            .map(|e| e.id),
        _ => None,
    };
    let stream = if item.browser_playable() { format!("/web/items/{id}/stream") } else { format!("/web/items/{id}/hls/main.m3u8") };
    Ok(inertia::render("Player", props! { item, stream, position_seconds, next }).into_response())
}

/// A channel's live encode, shared with the Jellyfin clients; its segments resolve under this path.
pub async fn live_playlist(_: Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Response> {
    let channel = Channel::find(id).await?.or_abort(404)?;
    Ok(live_tv::hls::playlist(&channel, "").await?.with_header("content-type", "application/vnd.apple.mpegurl"))
}

pub async fn live_segment(_: Authenticated<User>, Params((id, n)): Params<(Uuid, String)>) -> laravel::Result<Response> {
    let n: u32 = n.trim_end_matches(".ts").parse().ok().or_abort(404)?;
    Ok(live_tv::hls::segment(id, n)?.with_header("content-type", "video/mp2t"))
}

pub async fn stream(_: Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Response> {
    Item::query().with(Item::media).find(id).await?.or_abort(404)?.stream()
}

pub async fn progress(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>, form: Valid<Progress>) -> laravel::Result<StatusCode> {
    let item = Item::find(id).await?.or_abort(404)?;
    let event = if form.stopped { Event::Stop } else { Event::Progress };
    UserItem::record(user.id, &item, Playback { seconds: Some(form.position_seconds), event, resume: crate::jellyfin::api::playback::resume().await?, ..Default::default() }).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The web player's HLS: as a Jellyfin client asking H.264 and stereo AAC in MPEG-TS, with the tracks it picked.
fn web_output(choice: hls::Output) -> hls::Output {
    hls::Output { audio_channels: Some(2), audio_stream_index: choice.audio_stream_index, subtitle_stream_index: choice.subtitle_stream_index, subtitle_method: choice.subtitle_method, video_bit_rate: choice.video_bit_rate, max_width: choice.max_width, ..Default::default() }
}

pub async fn playlist(_: Authenticated<User>, Params(id): Params<Uuid>, Query(choice): Query<hls::Output>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<Response> {
    let item = Item::query().with(Item::media).filter(Item::id.eq(id)).first().await?.or_abort(404)?;
    let query = request.uri().query().unwrap_or_default().to_owned();
    Ok(hls::playlist(&transcoding.ffprobe, &item, &web_output(choice), |n, _| format!("/web/items/{id}/hls/{n}?{query}")).await?.with_header("content-type", "application/vnd.apple.mpegurl"))
}

pub async fn segment(_: Authenticated<User>, Params((id, n)): Params<(Uuid, u32)>, Query(choice): Query<hls::Output>, transcoding: Section<Transcoding>) -> laravel::Result<Response> {
    let item = Item::query().with(Item::media).filter(Item::id.eq(id)).first().await?.or_abort(404)?;
    let (bytes, mime) = hls::segment(&transcoding, &item, i64::from(n), &web_output(choice)).await?;
    Ok(bytes.with_header("content-type", mime))
}

