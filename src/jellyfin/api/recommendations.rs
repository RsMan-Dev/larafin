//! `GET /movies/recommendations`: Jellyfin 12.4's rows of the movies' Suggestions tab, built as `SimilarItemsManager`.

use crate::jellyfin::api::users::UserChoice;
use laravel::db::{self, col};
use laravel::prelude::*;
use laravel::str::Uuid;
use serde::Serialize;
use std::collections::HashSet;

use larafin_settings::server_id;
use crate::jellyfin::api::browse::ranked;
use crate::jellyfin::api::items::{restricted, visible};
use crate::jellyfin::api::listing;
use crate::jellyfin::defaults;
use crate::jellyfin::item_attributes::{ItemResource, ItemView};
use crate::jellyfin::name_id::guid;
use crate::jellyfin::resources::parse_id;
use crate::jellyfin::scoped::Scoped;
use crate::jellyfin::shape::Shape;
use crate::models::{Item, User, UserItem};

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecommendationQuery {
    parent_id: Option<String>,
    #[serde(default = "defaults::size::<5>")]
    category_limit: usize,
    #[serde(default = "defaults::size::<8>")]
    item_limit: usize,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct Recommendation {
    items: Vec<ItemResource>,
    recommendation_type: &'static str,
    baseline_item_name: String,
    category_id: String,
}

/// Jellyfin's `RecommendationType`, in its enum order.
const KINDS: [&str; 4] = ["SimilarToRecentlyPlayed", "SimilarToLikedItem", "HasDirectorFromRecentlyPlayed", "HasActorFromRecentlyPlayed"];

type Row = (usize, String, Uuid, Vec<Item>);

pub async fn index(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(q): Query<RecommendationQuery>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<ItemView, Vec<Recommendation>>> {
    let user = choice.user(me).await?;
    let (categories, per_row) = (q.category_limit, q.item_limit.min(1000));
    // Liked items may also be trailers and live programmes, as Jellyfin's EnableExternalContentInSuggestions allows.
    let mut kinds = vec!["Movie"];
    if crate::jellyfin::access::saved("system")["EnableExternalContentInSuggestions"].as_bool().unwrap_or(true) {
        kinds.extend(["Trailer", "LiveTvProgram"]);
    }
    let mut media = Item::query().filter(Item::kind.is_in(kinds) & Item::primary_version_id.is_null());
    if let Some(parent) = q.parent_id.as_deref().and_then(parse_id) {
        media = media.filter(Item::library_id.eq(parent));
    }
    if restricted(&user) {
        media = media.filter(visible(&user).await?);
    }
    let movies = media.clone().filter(Item::kind.eq("Movie"));
    let mine = |cond| UserItem::query().filter(UserItem::user_id.eq(user.id) & cond);
    let recent_ids: Vec<Uuid> = mine(UserItem::played.eq(true)).filter(UserItem::item_id.is_in(movies.clone().select_column(Item::id)))
        // Postgres puts NULLs first in a descending order, SQLite last: undated plays go last on both.
        .order_by(db::raw!("last_played_at is null")).order_by(UserItem::last_played_at.desc()).limit(7).pluck(UserItem::item_id).await?;
    let mut recent = movies.clone().filter(Item::id.is_in(&recent_ids)).get().await?;
    recent.sort_by_key(|i| recent_ids.iter().position(|r| *r == i.id));
    let liked = media.clone().filter(Item::id.is_in(mine(UserItem::is_favorite.eq(true) | UserItem::likes.eq(true)).select_column(UserItem::item_id)) & Item::id.is_not_in(&recent_ids))
        .order_by(db::random()).limit(10).get().await?;

    let mut similar = Vec::new();
    for (kind, baselines) in [(0, &recent), (1, &liked)] {
        let mut rows = Vec::new();
        for baseline in baselines.iter().take(categories) {
            let mut items = ranked(baseline, &user, per_row).await?;
            items.truncate(per_row);
            if !items.is_empty() {
                rows.push((kind, baseline.name.clone(), baseline.id, items));
            }
        }
        similar.push(rows.into_iter());
    }
    let first: Vec<Uuid> = recent.iter().take(6).map(|i| i.id).collect();
    let mut people = Vec::new();
    for (kind, roles) in [(2, &["Director"][..]), (3, &["Actor", "GuestStar"][..])] {
        // The names of the recent movies, in the order of those movies, then by name.
        let credits: Vec<(Uuid, String)> = db::table("item_person").join("people", col("people.id").eq(col("item_person.person_id")))
            .filter(col("item_person.item_id").is_in(first.clone()) & col("item_person.kind").is_in(roles.to_vec())).distinct().order_by("people.name")
            .select(["item_person.item_id", "people.name"]).get().await?;
        let mut names: Vec<String> = Vec::new();
        for id in &first {
            for (_, name) in credits.iter().filter(|(item, _)| item == id) {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
        }
        let mut rows = Vec::new();
        for name in names {
            // Directors match by role, actors by any role, unplayed only.
            let mut credited = db::table("item_person").join("people", col("people.id").eq(col("item_person.person_id"))).filter(col("people.name").eq(name.as_str()));
            if kind == 2 {
                credited = credited.filter(col("item_person.kind").eq("Director"));
            }
            let items = media.clone().filter(Item::id.is_in(credited.select(["item_person.item_id"])) & Item::id.is_not_in(mine(UserItem::played.eq(true)).select_column(UserItem::item_id)))
                .limit(per_row as u64 + 2).get().await?;
            // Jellyfin lists one title per IMDb id, an item without one standing alone.
            let mut seen = HashSet::new();
            let mut items: Vec<Item> = items.into_iter().filter(|i| i.provider_ids.as_ref().and_then(|p| p.value().get("Imdb").cloned()).is_none_or(|imdb| seen.insert(imdb))).collect();
            items.truncate(per_row);
            if !items.is_empty() {
                rows.push((kind, name.clone(), guid(&name), items));
            }
            if rows.len() >= categories {
                break;
            }
        }
        people.push(rows.into_iter());
    }
    // Round robin over the categories, the similar ones listed twice for double weight.
    let [mut recent_rows, mut liked_rows] = <[_; 2]>::try_from(similar).unwrap_or_else(|_| unreachable!());
    let [mut director_rows, mut actor_rows] = <[_; 2]>::try_from(people).unwrap_or_else(|_| unreachable!());
    let mut chosen: Vec<Row> = Vec::new();
    while chosen.len() < categories {
        let before = chosen.len();
        for pick in 0..6 {
            let next = match pick { 0 | 1 => recent_rows.next(), 2 | 3 => liked_rows.next(), 4 => director_rows.next(), _ => actor_rows.next() };
            if let Some(row) = next {
                chosen.push(row);
                if chosen.len() >= categories {
                    break;
                }
            }
        }
        if chosen.len() == before {
            break;
        }
    }
    chosen.sort_by_key(|r| r.0);
    // One view for all the rows: their items load together, then are split back by row.
    let lens: Vec<usize> = chosen.iter().map(|r| r.3.len()).collect();
    let mut all: Vec<Item> = chosen.iter_mut().flat_map(|r| std::mem::take(&mut r.3)).collect();
    let view = listing::view(&mut all, &user, server_id(), shape).await?;
    let mut all = all.into_iter();
    let out: Vec<Recommendation> = chosen
        .into_iter()
        .zip(lens)
        .map(|((kind, name, id, _), n)| Recommendation { items: all.by_ref().take(n).map(ItemResource).collect(), recommendation_type: KINDS[kind], baseline_item_name: name, category_id: id.simple().to_string() })
        .collect();
    Ok(Scoped(view, out))
}
