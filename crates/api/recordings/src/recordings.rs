//! Live TV recordings: the videos of the recordings libraries, one recording, its deletion, and the file being written.

use laravel::db;
use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::storage;
use laravel::str::Uuid;

use larafin_media_answers::media;
use larafin_accounts::UserChoice;
use larafin_db::{AdminPolicy, Genre, Item, Recording, User};
use larafin_item_resources::{ItemResource, ItemView, Page, Shape};
use larafin_json::Json;
use larafin_live_tv::Options;
use larafin_openapi::UseApi;
use larafin_scoped::Scoped;
use larafin_settings::server_id;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecordingQuery {
    #[serde(default)]
    is_in_progress: bool,
    is_movie: Option<bool>,
    is_series: Option<bool>,
    #[serde(default)]
    is_kids: bool,
    #[serde(default)]
    is_sports: bool,
    #[serde(default)]
    start_index: u64,
    limit: Option<u64>,
}

const RECORDED_KINDS: [&str; 3] = ["Movie", "Episode", "Video"];

/// The recordings libraries the user may open.
async fn recorded_libraries(user: &User) -> laravel::Result<Vec<Uuid>> {
    let libraries = Options::load().await?.ensure_libraries().await?;
    Ok(libraries.iter().filter(|l| larafin_item_query::library_allowed(user, Some(l.id))).map(|l| l.id).collect())
}

/// `GET /live_tv/recordings`: as Jellyfin's `GetEmbyRecordingsAsync`, the videos of the recordings libraries, newest first.
pub async fn recordings(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(q): Query<RecordingQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Page<ItemResource>>> {
    let user = choice.user(me).await?;
    user.authorize(AdminPolicy::live_tv_access, ()).await?;
    let libraries = recorded_libraries(&user).await?;
    let mut base = Item::query().filter(Item::library_id.is_in(libraries.clone()) & Item::kind.is_in(RECORDED_KINDS));
    let mut engine = vec![Item::library_id.is_in(libraries), Item::kind.is_in(RECORDED_KINDS)];
    for (asked, kind) in [(q.is_movie, "Movie"), (q.is_series, "Episode")] {
        let condition = match asked {
            Some(true) => Item::kind.eq(kind),
            Some(false) => Item::kind.ne(kind),
            None => continue,
        };
        base = base.filter(condition.clone());
        engine.push(condition);
    }
    // Jellyfin gathers the genres of both flags into one list: a recording with any of them matches.
    let genres: Vec<&str> = [(q.is_sports, &["Sports"][..]), (q.is_kids, &["Kids", "Children", "Family"][..])].into_iter().filter(|(asked, _)| *asked).flat_map(|(_, g)| g.iter().copied()).collect();
    if !genres.is_empty() {
        base = base.filter(Item::genres.exists_where(Genre::name.is_in(genres.clone())));
        engine.push(db::col("genres").is_in(genres));
    }
    // The path of a recording in progress has no twin in the engine: that listing stays in SQL.
    if q.is_in_progress {
        base = base.filter(Item::path.is_in(Recording::query().filter(Recording::status.eq("InProgress")).select_column(Recording::path)));
    }
    let start_index = q.start_index;
    let limit = q.limit.unwrap_or(u64::MAX);
    let engine_keys = if q.is_in_progress { None } else { larafin_item_query::keys_without_playlists(&user, engine, vec![db::col("created_micros").desc()], start_index, limit).await? };
    let (mut found, total_record_count) = match engine_keys {
        Some((keys, total)) => {
            let total = if shape.total() { total } else { start_index + keys.len() as u64 };
            (larafin_item_query::in_key_order(larafin_item_resources::eager(Item::query(), &shape, &user), keys).await?, total)
        }
        None => {
            let counted = base.clone();
            let found = larafin_item_resources::eager(base.order_by(Item::created_at.desc()).offset(start_index), &shape, &user);
            let found = match q.limit {
                Some(limit) => found.limit(limit),
                None => found,
            }
            .get()
            .await?;
            let total = larafin_item_resources::total_for(&shape, &counted, start_index, q.limit, found.len()).await?;
            (found, total)
        }
    };
    let view = larafin_item_resources::view(&mut found, &user, server_id(), shape).await?;
    Ok(Scoped(view, Page { items: found.into_iter().map(ItemResource).collect(), total_record_count, start_index, owner_id: None }))
}

/// `GET /live_tv/recordings/{id}`: a recording is an item; one still being written shows its recording, as every item does.
pub async fn recording(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, request: Request) -> laravel::Result<UseApi<Response, Json<larafin_item_detail::Detail>>> {
    let user = choice.user(me).await?;
    user.authorize(AdminPolicy::live_tv_access, ()).await?;
    larafin_item_detail::show(Authenticated(user), Query(UserChoice::default()), Params(id), request).await
}

/// `DELETE /live_tv/recordings/{id}`: the item goes, its file stays (Jellyfin's `DeleteFileLocation = false`); a recording still running is stopped first.
pub async fn destroy_recording(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<NoContent> {
    me.authorize(AdminPolicy::live_tv_management, ()).await?;
    let id = larafin_ids::parse_id(&id).or_abort(404)?;
    // As Jellyfin's GetItemById: any item, not only a recording.
    let item = Item::first_where(Item::id.eq(id)).await?.or_abort(404)?;
    larafin_deletion::remove(item, false).await?;
    Ok(NoContent)
}

/// `GET /live_tv/live_recordings/{id}/stream`: the file of the timer's recording as it is so far, as MPEG-TS.
pub async fn stream(Authenticated(me): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<UseApi<Response, media::Video>> {
    me.authorize(AdminPolicy::live_tv_access, ()).await?;
    let timer_id = larafin_ids::parse_id(&id).or_abort(404)?;
    let recording = Recording::first_where(Recording::timer_id.eq(timer_id) & Recording::status.eq("InProgress")).await?.or_abort(404)?;
    Ok(storage::disk("media")?.response(&recording.path)?.content_type("video/mp2t").into_response().into())
}
