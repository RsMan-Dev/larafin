use std::collections::{BTreeSet, HashMap, HashSet};

use laravel::db::{self, col};
use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_accounts::UserChoice;
use larafin_db::{LazyJson, User};
use larafin_item_query::{ItemQuery, conditions, engine_facets, studio_names};
use larafin_item_resources::{Page, Shape};
use larafin_json::Json;
use larafin_names::{NameCounts, NameDetail, Named, Paging, Tally, episodes_per_series, favorite_names, name_detail, name_user_data, scoped};
use larafin_settings::server_id;

use crate::bounds::within_bounds;
use crate::requests::counts_asked;

/// Studio counts of `names`: the items that carry the name, and the episodes whose series carries it.
pub(crate) async fn studio_counts(user: &User, query: &ItemQuery, names: &[String]) -> laravel::Result<Tally> {
    let conds = scoped(user, query).await?;
    // The item_values rows of the names find the items to read, instead of every item's studios.
    let linked = db::table("item_values").filter(col("item_values.kind").eq("studio") & col("item_values.value").is_in(names)).select(["item_id"]);
    let rows = conds.clone().into_iter().fold(db::table("items"), |q, c| q.filter(c))
        .filter(!col("studios").is_null() & col("id").is_in(linked))
        .select(["id", "kind", "series_id", "studios"])
        .get::<(Uuid, String, Option<Uuid>, LazyJson<Vec<String>>)>().await?;
    let wanted: HashSet<&String> = names.iter().collect();
    let own = |studios: &LazyJson<Vec<String>>| studios.iter().filter(|n| wanted.contains(n)).cloned().collect::<BTreeSet<String>>();
    let series: HashMap<Uuid, BTreeSet<String>> = rows.iter().filter(|r| r.1 == "Series").map(|r| (r.0, own(&r.3))).collect();
    let mut tally = Tally::new();
    let mut add = |name: &str, kind: &str, n: u64| *tally.entry(larafin_item_resources::studio_id(name)).or_default().entry(kind.to_owned()).or_default() += n;
    for (_, kind, series_id, studios) in &rows {
        let inherited = series_id.filter(|_| kind == "Episode").and_then(|s| series.get(&s));
        // An episode that repeats its series' studio is already among the series' episodes below.
        for name in own(studios).into_iter().filter(|n| !inherited.is_some_and(|i| i.contains(n))) {
            add(&name, kind, 1);
        }
    }
    let series_ids: Vec<Uuid> = series.keys().copied().collect();
    for (s, total) in episodes_per_series(conds, &series_ids).await? {
        for name in series.get(&s).into_iter().flatten() {
            add(name, "Episode", total);
        }
    }
    Ok(tally)
}

/// `GET /studios`: studios of the items matching the filters, by name.
pub async fn studios(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<ItemQuery>, Query(page): Query<Paging>, Query(shape): Query<Shape>) -> laravel::Result<Json<Page<Named>>> {
    let rules = larafin_db::current_sort_rules().await?;
    let user = choice.user(me).await?;
    let (favorite, query) = query.take_favorite();
    let studios = match engine_facets(&user, &query, &["studios"]).await? {
        Some(mut facets) => facets.remove("studios").unwrap_or_default().into_iter().collect(),
        None => studio_names(conditions(&user, &query).await?).await?,
    };
    let favorites = favorite_names(&user).await?;
    let term = page.search_term.as_deref().map(str::to_lowercase);
    let names: Vec<String> = studios.into_iter().filter(|n| term.as_ref().is_none_or(|t| n.to_lowercase().contains(t)) && within_bounds(n, &page, &rules))
        .filter(|n| favorite.is_none_or(|f| favorites.contains(&larafin_item_resources::studio_id(n)) == f)).collect();
    let start_index = page.start_index;
    let window: Vec<String> = names.iter().skip(start_index as usize).take(page.limit.unwrap_or(u64::MAX) as usize).cloned().collect();
    let tally = if counts_asked(&query, &shape) { Some(studio_counts(&user, &query, &window).await?) } else { None };
    let items = window.iter().map(|n| {
        let id = larafin_item_resources::studio_id(n);
        Named { counts: NameCounts::of(tally.as_ref(), &id), ..Named::new("Studio", id.clone(), n, server_id(), shape.user_data().then(|| name_user_data("Studio", n, &id, favorites.contains(&id)))) }
    }).collect();
    Ok(Json(Page { items, total_record_count: names.len() as u64, start_index, owner_id: None }))
}

/// `GET /studios/{name}`: one studio with its counts; an unknown name is a studio without items, as Jellyfin makes one.
pub async fn studio(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(name): Params<String>, Query(query): Query<ItemQuery>) -> laravel::Result<Json<NameDetail<Named>>> {
    let user = choice.user(me).await?;
    let id = larafin_item_resources::studio_id(&name);
    let favorite = favorite_names(&user).await?.contains(&id);
    let tally = studio_counts(&user, &query, std::slice::from_ref(&name)).await?;
    let user_data = Some(name_user_data("Studio", &name, &id, favorite));
    let resource = Named { counts: NameCounts::of(Some(&tally), &id), ..Named::new("Studio", id, &name, server_id(), user_data) };
    Ok(Json(name_detail(resource, &name).await?))
}
