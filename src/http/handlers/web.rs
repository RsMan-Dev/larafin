//! The web interface: Inertia pages signed in with the session guard, reading the Jellyfin API with the session's token.

use std::collections::BTreeMap;
use std::path::Path;

use laravel::auth::{Auth, Authenticated};
use laravel::config::Section;
use laravel::container::Inject;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::{ValidRequest, invalid};
use serde_json::value::RawValue;

use larafin_db::{AdminPolicy, Channel, Event, Item, Playback, User, UserItem};
use larafin_item_query::playable;
use larafin_item_resources::{ItemResource, Shape};
use larafin_link::Links;
use larafin_live_tv::ChannelResource;
use larafin_settings::Transcoding;

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[validate(anyone)]
pub struct Login {
    #[validate(required)]
    name: String,
    // Like Jellyfin, a user may have no password.
    #[schemars(with = "Option<String>")]
    password: Option<Password>,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[validate(anyone)]
pub struct QuickLogin {
    #[validate(required)]
    secret: String,
}

#[laravel::input]
#[derive(schemars::JsonSchema)]
#[validate(anyone)]
pub struct Progress {
    position_seconds: i64,
    #[serde(default)]
    stopped: bool,
    audio_stream_index: Option<i32>,
    subtitle_stream_index: Option<i32>,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
pub struct SearchQuery {
    // jellyfin-web links to its search page with ?query=
    #[serde(alias = "query")]
    q: Option<String>,
}

#[laravel::query]
#[derive(schemars::JsonSchema)]
pub struct PlayQuery {
    // the item page's "Depuis le début" asks for ?start=0 over the saved position
    start: Option<i64>,
    // the version picked on the item page: one of the item's alternate versions
    source: Option<Uuid>,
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
pub async fn wizard(Params(step): Params<String>) -> laravel::Result<Page> {
    let Some((_, page)) = WIZARD.iter().find(|(name, _)| *name == step) else { return Err(laravel::abort(404)) };
    if !larafin_accounts::pending().await? {
        return Err(laravel::abort(404));
    }
    Ok(inertia::render(format!("Wizard/{page}"), ()))
}

#[derive(serde::Serialize)]
struct Provider {
    id: String,
    name: String,
}

/// With the extensions that sign in through another service (hook `login`), each a button to `/web/login/<id>/start`.
#[laravel::auth::page(login)]
pub async fn show_login() -> Page {
    let providers: Vec<Provider> = larafin_extensions::with_hook("login").iter().map(|e| Provider { id: e.manifest.id.clone(), name: e.manifest.name.clone() }).collect();
    inertia::render("Login", props! { providers => providers })
}

pub async fn forgot_password() -> Page {
    inertia::render("ForgotPassword", ())
}

/// Imported Jellyfin hashes are upgraded first, so `validate` sees a Laravel hash.
pub async fn login(auth: Auth<User>, input: ValidRequest<Login>) -> laravel::Result<Redirect> {
    let (form, request) = input.into_parts();
    let password = form.password.clone().unwrap_or_else(|| "".into());
    let decided = larafin_extensions::check_password(&form.name, password.as_str()).await;
    let mut found = User::named(&form.name).await?;
    let verified = match (decided, found.as_mut()) {
        (Some(ok), _) => ok,
        (None, Some(user)) => larafin_accounts::verify(user, password.as_str()).await?,
        (None, None) => false,
    };
    let Some(user) = found.filter(|_| verified) else {
        invalid!(name => "Nom ou mot de passe incorrect.");
    };
    if let Some(reason) = larafin_accounts::refusal(&user, request.ip()).await? {
        invalid!(name => larafin_accounts::message(reason));
    }
    auth.login(&user).await?;
    Ok(Redirect::intended(home, ()))
}

/// Ends the browser session of an account that may no longer use the server, as the API refuses its token.
#[laravel::http::middleware]
pub async fn still_allowed(request: Request, next: laravel::http::Next) -> laravel::Result<Response> {
    if let Some(user) = request.user::<User>().await?
        && larafin_accounts::refusal(&user, request.ip()).await?.is_some()
    {
        larafin_accounts::revoke(&request).await?;
        request.session()?.invalidate()?;
        return Ok(redirect!(show_login).into_response());
    }
    Ok(next.run(request).await)
}

/// Signs the session in with an approved Quick Connect secret, as Jellyfin's login page does.
pub async fn quick_login(auth: Auth<User>, form: Valid<QuickLogin>) -> laravel::Result<Redirect> {
    let Some(user) = larafin_accounts::redeem(&form.secret).await? else {
        invalid!(secret => "Code expiré ou non approuvé.");
    };
    auth.login(&user).await?;
    Ok(Redirect::intended(home, ()))
}

pub async fn logout(auth: Auth<User>, inertia: Inertia, request: Request) -> laravel::Result<Redirect> {
    larafin_accounts::revoke(&request).await?;
    auth.logout().await?;
    inertia.clear_history();
    Ok(redirect!(show_login))
}

/// Pages read their data from the Jellyfin API with the session's token. A page loaded in full is sent with what it shows
/// first, named as the page reads it; a visit inside the app goes without: the page has it from its preload, or asks.
#[laravel::auth::page(home)]
pub async fn home(me: Authenticated<User>, request: Request) -> laravel::Result<Page> {
    let sent = if visit(&request) { Sent::new() } else {
        let (user, display, views) = tokio::join!(
            larafin_api_users::show(me.clone(), Params(me.0.id.simple().to_string())),
            display(&me),
            larafin_item_query::user_views(me.clone(), Query(larafin_accounts::UserChoice::default())),
        );
        sent([("user", answer(user).await), ("display", answer(display).await), ("views", answer(views).await)])
    };
    Ok(inertia::render("Home", props! { sent => sent }))
}

/// A library page, sent with the library and the display preferences its view starts from.
pub async fn library(me: Authenticated<User>, Params(id): Params<Uuid>, request: Request) -> laravel::Result<Page> {
    let id = id.simple().to_string();
    let sent = if visit(&request) { Sent::new() } else {
        let (view, display) = tokio::join!(larafin_item_detail::show(me.clone(), Query(larafin_accounts::UserChoice::default()), Params(id.clone()), request), display(&me));
        sent([("view", answer(view).await), ("display", answer(display).await)])
    };
    Ok(inertia::render("Library", props! { id => id, sent => sent }))
}

/// The item page, sent with the item and its similar items.
pub async fn item(me: Authenticated<User>, Params(id): Params<Uuid>, request: Request) -> laravel::Result<Page> {
    let id = id.simple().to_string();
    let sent = if visit(&request) { Sent::new() } else {
        let (item, similar) = tokio::join!(
            larafin_item_detail::show(me.clone(), Query(larafin_accounts::UserChoice::default()), Params(id.clone()), request),
            larafin_names::similar(me.clone(), Query(larafin_accounts::UserChoice::default()), Params(id.clone()), Query(larafin_names::Paging::first(12)), Query(Shape::default()), Query(larafin_names::SimilarQuery::default())),
        );
        sent([("item", answer(item).await), ("similar", answer(similar).await)])
    };
    Ok(inertia::render("Item", props! { id => id, sent => sent }))
}

/// What a page shows first, by the name the page reads it under.
type Sent = BTreeMap<&'static str, Box<RawValue>>;

fn sent<const N: usize>(answers: [(&'static str, Option<Box<RawValue>>); N]) -> Sent {
    answers.into_iter().filter_map(|(name, body)| Some((name, body?))).collect()
}

/// A visit from inside the app, as opposed to a page loaded in full.
fn visit(request: &Request) -> bool {
    request.header("x-inertia").is_some()
}

/// The display preferences the web client keeps, as it asks for them.
async fn display(me: &Authenticated<User>) -> laravel::Result<impl IntoResponse> {
    larafin_server_info::show_display_preferences(me.clone(), Params("usersettings".into()), Query(larafin_server_info::ClientFilter::of("emby"))).await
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
    let position_seconds = UserItem::first_where(UserItem::user_id.eq(user.id) & UserItem::item_id.eq(id)).await?.map_or(0, |r| r.position_ms / 1000);
    let stream = format!("/web/items/{id}/stream");
    Ok(inertia::render("Reader", props! { item => ItemResource(item), stream, format, position_seconds }))
}

pub async fn search(_: Authenticated<User>, Query(query): Query<SearchQuery>) -> Page {
    inertia::render("Search", props! { q => query.q.unwrap_or_default() })
}

/// A page an extension draws: its client fills the page for `path`.
pub async fn extension(_: Authenticated<User>, Params((id, path)): Params<(String, String)>) -> laravel::Result<Page> {
    larafin_extensions::get(&id).filter(|e| e.enabled).or_abort(404)?;
    Ok(inertia::render("Extension", props! { id => id, path => path }))
}

pub async fn extension_home(_: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Page> {
    larafin_extensions::get(&id).filter(|e| e.enabled).or_abort(404)?;
    Ok(inertia::render("Extension", props! { id => id, path => String::new() }))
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
    let Some(item) = Item::query().with(Item::media).filter(Item::id.eq(id) & larafin_item_query::api_access::visible(&user).await?).first().await? else {
        // A TV channel plays its live encode; there is no position to resume nor a next item.
        let channel = Channel::find(id).await?.or_abort(404)?;
        user.authorize(AdminPolicy::live_tv_access, ()).await?;
        let stream = format!("/web/items/{id}/live.m3u8");
        return Ok(inertia::render("Player", props! { item => ChannelResource(channel), stream, position_seconds => 0, next => None::<Uuid>, previous => None::<Uuid>, live => true }).into_response());
    };
    if item.kind == "Photo" {
        return Ok(Redirect::to(format!("/web/items/{id}/slideshow")).into_response());
    }
    if item.kind == "Book" {
        return Ok(Redirect::to(format!("/web/items/{id}/read")).into_response());
    }
    item.media_data().or_abort(404)?;
    let saved = UserItem::first_where(UserItem::user_id.eq(user.id) & UserItem::item_id.eq(id)).await?.map_or(0, |r| r.position_ms / 1000);
    let position_seconds = query.start.unwrap_or(saved);
    let (season, number) = (item.parent_index_number.unwrap_or(0), item.index_number.unwrap_or(0));
    let (next, previous) = match (item.kind.as_str(), item.series_id) {
        ("Episode", Some(series)) => {
            let episodes = || Item::query().filter(Item::series_id.eq(series) & Item::kind.eq("Episode"));
            let next = episodes()
                .filter(Item::parent_index_number.gt(season) | (Item::parent_index_number.eq(season) & Item::index_number.gt(number)))
                .order_by(Item::parent_index_number)
                .order_by(Item::index_number)
                .first()
                .await?
                .map(|e| e.id);
            let previous = episodes()
                .filter(Item::parent_index_number.lt(season) | (Item::parent_index_number.eq(season) & Item::index_number.lt(number)))
                .order_by(Item::parent_index_number.desc())
                .order_by(Item::index_number.desc())
                .first()
                .await?
                .map(|e| e.id);
            (next, previous)
        }
        _ => (None, None),
    };
    let version = match query.source.filter(|s| *s != id) {
        Some(s) => Some(Item::query().with(Item::media).filter(Item::id.eq(s) & Item::primary_version_id.eq(id)).first().await?.or_abort(404)?),
        None => None,
    };
    let played = version.as_ref().unwrap_or(&item);
    let source = played.id;
    // The page asks PlaybackInfo with its device profile and follows the answer; this is only the direct URL.
    let stream = format!("/web/items/{source}/stream");
    Ok(inertia::render("Player", props! { item => ItemResource(item), stream, position_seconds, next, previous, source }).into_response())
}

/// A channel's live encode, shared with the Jellyfin clients; its segments resolve under this path.
pub async fn live_playlist(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Response> {
    user.authorize(AdminPolicy::live_tv_access, ()).await?;
    let channel = Channel::find(id).await?.or_abort(404)?;
    Ok(larafin_live_tv::playlist(&channel, "").await?.with_header("content-type", "application/vnd.apple.mpegurl"))
}

pub async fn live_segment(Authenticated(user): Authenticated<User>, Params((id, n)): Params<(Uuid, String)>) -> laravel::Result<Response> {
    user.authorize(AdminPolicy::live_tv_access, ()).await?;
    let n: u32 = n.trim_end_matches(".ts").parse().ok().or_abort(404)?;
    Ok(larafin_live_tv::segment(id, n).await?.with_header("content-type", "video/mp2t"))
}

pub async fn stream(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Response> {
    playable(&user, id).await?.stream()
}

pub async fn progress(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>, form: Valid<Progress>) -> laravel::Result<StatusCode> {
    let item = larafin_item_query::find_visible(id, &user).await?.or_abort(404)?;
    let event = if form.stopped { Event::Stop } else { Event::Progress };
    UserItem::record(user.id, &item, Playback { position_ms: Some(form.position_seconds * 1000), audio_stream_index: form.audio_stream_index, subtitle_stream_index: form.subtitle_stream_index, event, resume: larafin_playback::resume().await? }).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The web player's HLS: stereo, with the codecs, ranges and limits the page found it plays; the run's owner is its play session.
fn web_output(choice: larafin_hls::Output) -> larafin_hls::Output {
    larafin_hls::Output { audio_channels: Some(2), device_id: None, ..choice }
}

pub async fn playlist(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>, Query(choice): Query<larafin_hls::Output>, transcoding: Section<Transcoding>, request: Request) -> laravel::Result<Response> {
    let item = playable(&user, id).await?;
    let query = request.uri().query().unwrap_or_default().to_owned();
    Ok(larafin_hls::playlist(&transcoding.ffprobe, &item, &web_output(choice), |n, _, _| format!("/web/items/{id}/hls/{n}?{query}")).await?.with_header("content-type", "application/vnd.apple.mpegurl"))
}

pub async fn segment(Authenticated(user): Authenticated<User>, Params((id, n)): Params<(Uuid, i64)>, Query(choice): Query<larafin_hls::Output>, transcoding: Section<Transcoding>, links: Inject<Links>) -> laravel::Result<Response> {
    let requested = std::time::Instant::now();
    let item = playable(&user, id).await?;
    // -1 is the fMP4 header the playlist's EXT-X-MAP names.
    let output = web_output(choice);
    let (bytes, mime) = larafin_hls::segment(&transcoding, &item, n, &output, &mut larafin_timing::Timing::start(n)).await?;
    Ok(larafin_hls::response(links, bytes, mime, n, &output, requested))
}
