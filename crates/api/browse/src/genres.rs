use laravel::db::col;
use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_accounts::UserChoice;
use larafin_db::{Genre, Item, User};
use larafin_ids::parse_id;
use larafin_item_query::{ItemQuery, all_genres, conditions, engine_facets, library_of};
use larafin_item_resources::{Page, Shape};
use larafin_json::Json;
use larafin_names::{NameCounts, NameDetail, Named, Paging, favorite_names, genre_counts, genre_of, tagging};
use larafin_settings::server_id;

use crate::bounds::named_by;
use crate::requests::{counts_asked, favorite_uuids};

/// `GET /genres`: genres with at least one item matching the filters, by name.
pub async fn genres(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, query: Query<ItemQuery>, page: Query<Paging>, shape: Query<Shape>) -> laravel::Result<Json<Page<Named>>> {
    let auth = Authenticated(choice.user(me).await?);
    let counted = counts_asked(&query, &shape);
    // A parent that is a music library lists its genres as Jellyfin's GetMusicGenres does.
    let music = match query.parent_id.as_deref().and_then(parse_id) {
        Some(parent) => library_of(parent).await?.is_some_and(|(l, path)| path.is_none() && matches!(l.kind.as_str(), "music" | "musicvideos")),
        None => false,
    };
    genres_of(auth, query, page, shape, counted, if music { "MusicGenre" } else { "Genre" }).await
}

/// The ids of the genres named by `page`'s term or bounds, when it has any: the genres are filtered by name, not their items.
pub(crate) async fn named_genres(page: &Paging) -> laravel::Result<Option<Vec<Uuid>>> {
    let rules = larafin_db::current_sort_rules().await?;
    let filtered = page.search_term.is_some() || page.name_starts_with.is_some() || page.name_starts_with_or_greater.is_some() || page.name_less_than.is_some();
    if !filtered {
        return Ok(None);
    }
    Ok(Some(all_genres().await?.into_iter().filter(|(_, name)| named_by(name, page, &rules)).map(|(id, _)| id).collect()))
}

/// Genres of `kind` ("Genre" or "MusicGenre") with an item matching the filters, by name, as Jellyfin's GetGenres lists them.
pub(crate) async fn genres_of(Authenticated(user): Authenticated<User>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>, Query(shape): Query<Shape>, counted_asked: bool, kind: &'static str) -> laravel::Result<Json<Page<Named>>> {
    let (favorite, query) = query.take_favorite();
    // The items filter by the item query alone: the search term and name bounds are the genres' own.
    let mut items = query.clone();
    (items.search_term, items.name_starts_with, items.name_starts_with_or_greater, items.name_less_than) = (None, None, None, None);
    let scope = match engine_facets(&user, &items, &["genres"]).await? {
        Some(mut facets) => Genre::name.is_in(facets.remove("genres").unwrap_or_default()),
        None => tagging(conditions(&user, &items).await?.into_iter().fold(Item::query(), |q, c| q.filter(c)), &items),
    };
    let mut base = Genre::query().filter(scope);
    if let Some(favorite) = favorite {
        let ids = favorite_uuids(&favorite_names(&user).await?);
        base = base.filter(if favorite { Genre::id.is_in(ids) } else { Genre::id.is_not_in(ids) });
    }
    if let Some(ids) = named_genres(&page).await? {
        base = base.filter(Genre::id.is_in(ids));
    }
    // Only the name is sorted on; the other SortBy fields do not order genres.
    let descending = larafin_media_source::csv(query.sort_order.as_deref().unwrap_or_default()).first().is_some_and(|o| o == "Descending");
    let counted = base.clone();
    let start_index = page.start_index;
    let found = base.order_by(if descending { col("genres.name").desc() } else { col("genres.name").asc() }).offset(start_index);
    let genres = match page.limit {
        Some(limit) => found.limit(limit),
        None => found,
    }
    .get()
    .await?;
    let total_record_count = larafin_item_resources::total_for(&shape, &counted, start_index, page.limit, genres.len()).await?;
    let ids: Vec<Uuid> = genres.iter().map(|g| g.id).collect();
    let tally = if counted_asked { Some(genre_counts(&user, &query, &ids).await?) } else { None };
    let items = genres.iter().map(|g| {
        let id = g.id.simple().to_string();
        Named { counts: NameCounts::of(tally.as_ref(), &id), ..Named::new(kind, id, &g.name, server_id(), None) }
    }).collect();
    Ok(Json(Page { items, total_record_count, start_index, owner_id: None }))
}

/// `GET /music_genres`: the genres of the items matching the filters, as `MusicGenre`.
pub async fn music_genres(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, query: Query<ItemQuery>, page: Query<Paging>, shape: Query<Shape>) -> laravel::Result<Json<Page<Named>>> {
    let auth = Authenticated(choice.user(me).await?);
    // Jellyfin counts a music genre's items only when asked.
    let counted = shape.has("ItemCounts");
    genres_of(auth, query, page, shape, counted, "MusicGenre").await
}

/// `GET /music_genres/{name}`: one genre as `MusicGenre`.
pub async fn music_genre(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, name: Params<String>, query: Query<ItemQuery>) -> laravel::Result<Json<NameDetail<Named>>> {
    let auth = Authenticated(choice.user(me).await?);
    genre_of("MusicGenre", auth, name, query).await
}
