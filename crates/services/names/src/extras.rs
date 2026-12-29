//! The years of the items a user may see, as the name resources Jellyfin lists them by.

use std::collections::HashMap;

use laravel::prelude::*;
use laravel::str::Uuid;

use crate::browse::{Named, Paging, name_user_data};
use larafin_accounts::UserChoice;
use larafin_db::name_id::name_id;
use larafin_db::{Item, User};
use larafin_item_query::{ItemQuery, conditions, restricted};
use larafin_item_resources::Page;
use larafin_json::Json;
use larafin_settings::server_id;

/// A year as a `Named`, with the placeholder user data Jellyfin gives it.
pub fn year_resource(year: i32, server_id: &str) -> Named {
    let (name, id) = (year.to_string(), name_id("Year", &year.to_string()).simple().to_string());
    Named::new("Year", id.clone(), &name, server_id, Some(name_user_data("Year", &name, &id, false)))
}

/// `GET /years`: the distinct years of the matching items, newest first.
pub async fn years(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(mut query): Query<ItemQuery>, Query(page): Query<Paging>) -> laravel::Result<Json<Page<Named>>> {
    let user = choice.user(me).await?;
    // Jellyfin lists the years of a parent recursively unless told otherwise.
    query.recursive.get_or_insert(true);
    let matching = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    // Jellyfin sorts ascending when a SortBy comes without SortOrder; without SortBy it leaves them unsorted, newest first here.
    let ascending = query.sort_by.is_some() && query.sort_order.as_deref().unwrap_or("Ascending").starts_with("Ascending");
    let order = if ascending { Item::year.asc() } else { Item::year.desc() };
    let years: Vec<i32> = matching.filter(!Item::year.is_null()).distinct().order_by(order).pluck(Item::year).await?.into_iter().flatten().filter(|y| *y > 0).collect();
    let start = page.start_index as usize;
    let items = years.iter().skip(start).take(page.limit.map_or(usize::MAX, |l| l as usize)).map(|y| year_resource(*y, server_id())).collect();
    Ok(Json(Page { items, total_record_count: years.len() as u64, start_index: start as u64, owner_id: None }))
}

/// `GET /years/{year}`: any year above zero, as Jellyfin makes one when asked, with the counts of its items.
pub async fn year(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(year): Params<i32>, Query(query): Query<ItemQuery>) -> laravel::Result<Json<crate::browse::NameDetail<Named>>> {
    let user = choice.user(me).await?;
    if year <= 0 {
        return Err(laravel::abort(400));
    }
    let related = ["Audio", "Episode", "Movie", "LiveTvProgram", "MusicAlbum", "MusicArtist", "MusicVideo", "Series", "Trailer"];
    let rows = conditions(&user, &query).await?.into_iter().fold(laravel::db::table("items"), |q, c| q.filter(c))
        .filter(laravel::db::col("year").eq(year) & laravel::db::col("kind").is_in(related))
        .group_by(["kind"]).select(("kind", laravel::db::col("*").count().alias("total"))).get::<(String, i64)>().await?;
    let resource = year_resource(year, server_id());
    let tally = HashMap::from([(resource.base.id.to_string(), rows.into_iter().map(|(kind, n)| (kind, n as u64)).collect())]);
    let resource = Named { counts: crate::browse::NameCounts::of(Some(&tally), &resource.base.id.to_string()), ..resource };
    Ok(Json(crate::browse::name_detail(resource, &year.to_string()).await?))
}

/// The year whose id is `id`, if `user` may see one of its items. A year's id is a hash of its name, so the distinct
/// years, versions included, are matched one by one.
pub async fn visible_year(user: &User, id: Uuid) -> laravel::Result<Option<i32>> {
    // shortcut: a year first stored in the last minute answers 404 until the cache expires; forget it on writes if that matters.
    let years: Vec<i32> = laravel::cache::store("memory")?.remember("jellyfin.years", 1.minutes(), || async {
        Ok(Item::query().filter(!Item::year.is_null()).distinct().pluck(Item::year).await?.into_iter().flatten().collect::<Vec<i32>>())
    }).await?;
    let Some(year) = years.into_iter().find(|y| name_id("Year", &y.to_string()) == id) else { return Ok(None) };
    let mut visible = Item::query().filter(Item::year.eq(year));
    if restricted(user) {
        visible = visible.filter(larafin_item_query::api_access::visible(user).await?);
    }
    Ok(visible.exists().await?.then_some(year))
}
