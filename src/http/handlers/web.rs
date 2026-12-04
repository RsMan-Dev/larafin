//! The web interface: Inertia pages over the models, signed in with the session guard.

use std::collections::HashMap;

use laravel::auth::{Auth, Authenticated};
use laravel::config::Section;
use laravel::db;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::invalid;
use serde::Serialize;

use crate::config::transcoding::Transcoding;
use crate::hls;
use crate::models::{Image, Item, Library, Playback, User, UserItem};

#[laravel::input]
#[validate(anyone)]
pub struct Login {
    #[validate(required)]
    name: String,
    // Like Jellyfin, a user may have no password.
    password: Option<Password>,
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
    q: Option<String>,
}

/// What a poster or a thumbnail in a row or grid shows.
#[derive(Serialize)]
pub struct Card {
    id: Uuid,
    name: String,
    kind: String,
    year: Option<i32>,
    subtitle: Option<String>,
    image: Option<String>,
    progress: Option<u8>,
    played: bool,
}

fn has_image(images: &Option<db::Json<Vec<Image>>>, kind: &str) -> bool {
    images.as_ref().is_some_and(|list| list.iter().any(|i| i.kind == kind))
}

fn image_url(id: Uuid, kind: &str, width: u32) -> String {
    format!("/items/{}/images/{kind}?max_width={width}", id.simple())
}

/// Cards for `items`, with the user's progress, in the same order.
async fn cards(items: &[Item], user: &User) -> laravel::Result<Vec<Card>> {
    let ids: Vec<Uuid> = items.iter().map(|i| i.id).collect();
    let data: HashMap<Uuid, UserItem> =
        UserItem::query().filter(UserItem::user_id.eq(user.id) & UserItem::item_id.is_in(&ids)).get().await?.into_iter().map(|d| (d.item_id, d)).collect();
    Ok(items
        .iter()
        .map(|item| {
            let row = data.get(&item.id);
            let runtime = item.runtime_seconds.unwrap_or(0).max(1) as i64;
            let image = if has_image(&item.images, "Primary") {
                Some(image_url(item.id, "Primary", 300))
            } else {
                item.series_id.map(|series| image_url(series, "Primary", 300))
            };
            let subtitle = match (item.kind.as_str(), item.parent_index_number, item.index_number) {
                ("Episode", Some(season), Some(episode)) => Some(format!("S{season}:E{episode}")),
                _ => None,
            };
            Card {
                id: item.id,
                name: item.name.clone(),
                kind: item.kind.clone(),
                year: item.year,
                subtitle,
                image,
                progress: row.filter(|r| r.position_seconds > 0).map(|r| (r.position_seconds as i64 * 100 / runtime).min(100) as u8),
                played: row.is_some_and(|r| r.played),
            }
        })
        .collect())
}

#[laravel::auth::page(login)]
pub async fn show_login() -> Page {
    inertia::render("Login", ())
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

pub async fn logout(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout().await?;
    inertia.clear_history();
    Ok(redirect!(show_login))
}

#[derive(Serialize)]
struct Row {
    library: Library,
    items: Vec<Card>,
}

#[laravel::auth::page(home)]
pub async fn home(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let libraries = Library::query().order_by(Library::name).get().await?;
    let started: Vec<Uuid> = UserItem::query()
        .filter(UserItem::user_id.eq(user.id) & UserItem::position_seconds.gt(0) & UserItem::played.eq(false))
        .order_by(UserItem::last_played_at.desc())
        .limit(16)
        .pluck(UserItem::item_id)
        .await?;
    let mut by_id: HashMap<Uuid, Item> = Item::query().filter(Item::id.is_in(&started)).get().await?.into_iter().map(|i| (i.id, i)).collect();
    let resume: Vec<Item> = started.iter().filter_map(|id| by_id.remove(id)).collect();
    let mut next_up = Item::next_up(&user, None, None, None).await?;
    next_up.truncate(16);
    let mut latest = Vec::new();
    for library in libraries.iter().filter(|l| l.kind != "boxsets") {
        // shortcut: one query per library; there are a handful.
        let items = Item::query().filter(Item::library_id.eq(library.id) & Item::parent_id.is_null()).order_by(Item::created_at.desc()).limit(16).get().await?;
        latest.push(Row { library: library.clone(), items: cards(&items, &user).await? });
    }
    Ok(inertia::render("Home", props! { libraries, resume => cards(&resume, &user).await?, next_up => cards(&next_up, &user).await?, latest }))
}

/// Every top-level item of a library, by name: the page windows the grid itself.
pub async fn library(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Page> {
    let library = Library::find(id).await?.or_abort(404)?;
    let items = Item::query().filter(Item::library_id.eq(id) & Item::parent_id.is_null()).order_by(Item::sort_name).get().await?;
    Ok(inertia::render("Library", props! { library, items => cards(&items, &user).await? }))
}

/// Children of a series, season or collection, in watching order.
async fn children(item: &Item) -> laravel::Result<Vec<Item>> {
    Ok(match item.kind.as_str() {
        "Series" => Item::query().filter(Item::parent_id.eq(item.id) & Item::kind.eq("Season")).order_by(Item::index_number).get().await?,
        "Season" => Item::query().filter(Item::parent_id.eq(item.id)).order_by(Item::index_number).get().await?,
        "BoxSet" => item.members().query().order_by(Item::year).get().await?,
        _ => Vec::new(),
    })
}

/// What the play button starts: the item itself, or for a series its next episode, else its first.
async fn playable(item: &Item, user: &User) -> laravel::Result<Option<Uuid>> {
    if item.media.is_some() {
        return Ok(Some(item.id));
    }
    let series = match item.kind.as_str() {
        "Series" => item.id,
        "Season" => item.series_id.or_abort(404)?,
        _ => return Ok(None),
    };
    if let Some(next) = Item::next_up(user, Some(series), None, None).await?.into_iter().next() {
        return Ok(Some(next.id));
    }
    let first = Item::query().filter(Item::series_id.eq(series) & Item::kind.eq("Episode") & Item::parent_index_number.gt(0));
    let first = if item.kind == "Season" { first.filter(Item::parent_id.eq(item.id)) } else { first };
    Ok(first.order_by(Item::parent_index_number).order_by(Item::index_number).first().await?.map(|e| e.id))
}

#[derive(Serialize)]
struct CastMember {
    name: String,
    role: Option<String>,
    kind: String,
    image: Option<String>,
}

pub async fn item(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Page> {
    let item = Item::query().with(Item::genres).with(Item::people).find_or_fail(id).await?;
    let genres: Vec<String> = item.genres.try_loaded().into_iter().flatten().map(|g| g.name.clone()).collect();
    let mut cast: Vec<_> = item.people.try_loaded().into_iter().flatten().collect();
    cast.sort_by_key(|p| (p.join.kind != "Actor", p.join.position));
    let people: Vec<CastMember> = cast
        .into_iter()
        .take(12)
        .map(|p| CastMember { name: p.name.clone(), role: p.join.role.clone(), kind: p.join.kind.clone(), image: has_image(&p.images, "Primary").then(|| format!("/persons/{}/images/Primary?max_width=160", p.name)) })
        .collect();
    let poster = cards(std::slice::from_ref(&item), &user).await?.into_iter().next();
    let backdrop = if has_image(&item.images, "Backdrop") { Some(item.id) } else { item.series_id }.map(|id| image_url(id, "Backdrop", 1280));
    let children = cards(&children(&item).await?, &user).await?;
    let play = playable(&item, &user).await?;
    Ok(inertia::render("Item", props! { item, poster, backdrop, genres, people, children, play }))
}

pub async fn player(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Page> {
    let item = Item::find(id).await?.or_abort(404)?;
    item.media.as_ref().or_abort(404)?;
    let position_seconds = UserItem::first_where(UserItem::user_id.eq(user.id) & UserItem::item_id.eq(id)).await?.map_or(0, |r| r.position_seconds);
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
    Ok(inertia::render("Player", props! { item, stream, position_seconds, next }))
}

pub async fn stream(_: Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Response> {
    Item::find(id).await?.or_abort(404)?.stream()
}

pub async fn progress(Authenticated(user): Authenticated<User>, Params(id): Params<Uuid>, form: Valid<Progress>) -> laravel::Result<StatusCode> {
    let item = Item::find(id).await?.or_abort(404)?;
    UserItem::record(user.id, &item, Playback { seconds: Some(form.position_seconds), stopped: form.stopped, ..Default::default() }).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn playlist(_: Authenticated<User>, Params(id): Params<Uuid>) -> laravel::Result<Response> {
    let runtime = Item::find(id).await?.or_abort(404)?.runtime_seconds.or_abort(404)?;
    Ok(hls::playlist(f64::from(runtime), |n| format!("/web/items/{id}/hls/{n}")).with_header("content-type", "application/vnd.apple.mpegurl"))
}

pub async fn segment(_: Authenticated<User>, Params((id, n)): Params<(Uuid, u32)>, transcoding: Section<Transcoding>) -> laravel::Result<Response> {
    let file = Item::find(id).await?.or_abort(404)?.local_path()?;
    Ok(hls::segment(&transcoding.ffmpeg, &file, id, n, None, None).await?.with_header("content-type", "video/mp2t"))
}

/// Movies, series and episodes whose name contains the query.
pub async fn search(Authenticated(user): Authenticated<User>, Query(query): Query<SearchQuery>) -> laravel::Result<Page> {
    let q = query.q.unwrap_or_default();
    let items = if q.trim().is_empty() {
        Vec::new()
    } else {
        // Same keys and order as the API: folded accents, original titles.
        let keys = Item::search(Item::search_key(&q)).keys().await?;
        let matches = Item::query().filter(Item::id.is_in(keys) & Item::kind.is_in(["Movie", "Series", "Episode"]));
        crate::jellyfin::api::items::by_relevance(matches, &q).limit(60).get().await?
    };
    Ok(inertia::render("Search", props! { q, results => cards(&items, &user).await? }))
}
