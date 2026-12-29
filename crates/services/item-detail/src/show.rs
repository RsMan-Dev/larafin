//! `GET /items/{id}`: the detail of an item, a library, a person or a year.
use laravel::prelude::*;
use serde::Serialize;

use larafin_accounts::UserChoice;
use larafin_db::{Channel, Item, Person, Program, User};
use larafin_ids::parse_id;
use larafin_item_query::{View, library_allowed, library_of, live_tv_view, may_see, physical_folder, playlists_folder, playlists_id, playlists_view_id, view};
use larafin_item_resources::{ItemResource, Shape, extends};
use larafin_json::Json;
use larafin_names::{PersonResource, PersonView, favorite_names};
use larafin_openapi::UseApi;
use larafin_settings::{Tmdb, server_id};

/// The media part of an item's detail: every version.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct MediaDetail {
    #[serde(skip_serializing_if = "Option::is_none")]
    media_source_count: Option<usize>,
    media_sources: Vec<larafin_media_source::MediaSourceJson>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct ItemDetail {
    #[serde(flatten)]
    #[schemars(schema_with = "extends::<ItemResource>")]
    item: ItemResource,
    #[serde(flatten)]
    media: Option<MediaDetail>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct PersonDetail {
    #[serde(flatten)]
    #[schemars(schema_with = "extends::<PersonResource>")]
    person: PersonResource,
    movie_count: u64,
    series_count: u64,
    episode_count: u64,
}

/// What `GET /items/{id}` answers: a library, a person or an item.
#[derive(Serialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Detail {
    Library(View),
    Person(PersonDetail),
    Item(Box<ItemDetail>),
    Year(larafin_names::Named),
}

/// `GET /items/{id}`: one item with its genres.
pub async fn show(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(id): Params<String>, request: Request) -> laravel::Result<UseApi<Response, Json<Detail>>> {
    let rules = larafin_db::current_sort_rules().await?;
    let user = choice.user(me).await?;
    let id = parse_id(&id).or_abort(404)?;
    // Ids are UUIDs, unique across tables: the item is looked up first, the library and person only on a miss.
    let mut item = match larafin_item_resources::eager(Item::query(), &Shape::full(), &user).find(id).await? {
        Some(item) if may_see(&user, &item).await? => item,
        Some(_) => return Err(laravel::abort(404)),
        None => {
            if let Some((library, path)) = library_of(id).await?.filter(|(l, _)| library_allowed(&user, Some(l.id))) {
                let children = Item::query().filter(Item::library_id.eq(library.id) & Item::parent_id.is_null() & Item::owner_id.is_null()).count().await? as i64;
                return Ok(Json(Detail::Library(match path {
                    Some(path) => physical_folder(&library, &path, children, server_id(), &rules),
                    None => view(&library, children, server_id(), &rules),
                })).into_response().into());
            }
            if id == playlists_id() || id == user.id || id == playlists_view_id(&user) {
                return Ok(Json(Detail::Library(playlists_folder(&user, server_id()).await?)).into_response().into());
            }
            if let Some(live) = live_tv_view(user.clone(), server_id()).await?.filter(|v| v.base.id.to_string() == id.simple().to_string()) {
                return Ok(Json(Detail::Library(live)).into_response().into());
            }
            if let Some(channel) = Channel::find(id).await? {
                return Ok(larafin_live_tv::one(channel, &user, server_id()).await?.into_response().into());
            }
            // Same answer and same live TV access as `/LiveTv/Programs/{id}`.
            if let Some(program) = Program::find(id).await? {
                return Ok(larafin_live_tv::one_program(program, &user, server_id()).await?.into_response().into());
            }
            if let Some(mut person) = Person::find(id).await? {
                // Jellyfin refreshes a person's detail on demand; a failed TMDB call must not fail the detail.
                if let Err(e) = larafin_metadata::refresh_person(&mut person, laravel::config().section::<Tmdb>()).await {
                    tracing::warn!(person = person.name, error = ?e, "TMDB person refresh failed");
                }
                // The client shows a section per kind with a non-zero count.
                let visible = larafin_item_query::api_access::visible(&user).await?;
                let of_kind = |kind: &str| Item::query().filter(Item::kind.eq(kind) & Item::people.exists_where(Person::id.eq(id)) & visible.clone());
                let view = PersonView { server_id: server_id().to_owned(), favorites: favorite_names(&user).await?, user_data: true, tally: None };
                let detail = PersonDetail { person: PersonResource(person), movie_count: of_kind("Movie").count().await?, series_count: of_kind("Series").count().await?, episode_count: of_kind("Episode").count().await? };
                return Ok(view.scope(|| Json(Detail::Person(detail)).into_response()).into());
            }
            let year = larafin_names::visible_year(&user, id).await?.or_abort(404)?;
            return Ok(Json(Detail::Year(larafin_names::year_resource(year, server_id()))).into_response().into());
        }
    };
    let deletable = larafin_deletion::can_delete(&user, &item).await?;
    let mut view = larafin_item_resources::view(std::slice::from_mut(&mut item), &user, server_id(), Shape::full()).await?;
    view.culture = larafin_item_resources::culture(&request).await?;
    view.detail = true;
    if deletable {
        view.deletable.insert(item.id);
    }
    let media = if item.media_data().is_some() {
        let versions = larafin_playback::loaded(&item);
        let mut sources: Vec<larafin_media_source::MediaSourceJson> = versions.iter().map(|v| larafin_item_resources::listed_media_source(v, &view.culture)).collect();
        larafin_item_resources::with(&item, &view.config, item.user_data.try_loaded().and_then(Option::as_ref), item.series.try_loaded().and_then(Option::as_ref).or_else(|| item.owner.try_loaded().and_then(Option::as_ref)), &mut sources);
        if user.is_admin {
            sources.iter_mut().zip(&versions).for_each(|(s, v)| s.path = larafin_item_resources::server_path(v));
        }
        Some(MediaDetail { media_source_count: (sources.len() != 1).then_some(sources.len()), media_sources: sources })
    } else {
        None
    };
    Ok(view.scope(|| Json(Detail::Item(Box::new(ItemDetail { item: ItemResource(item), media }))).into_response()).into())
}
