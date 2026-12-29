use laravel::db::{self, col};
use laravel::prelude::*;
use laravel::str::Uuid;

use larafin_accounts::UserChoice;
use larafin_db::{Item, Person, User};
use larafin_ids::parse_id;
use larafin_item_query::api_access::visible;
use larafin_item_query::restricted;
use larafin_item_resources::{Page, Shape};
use larafin_names::{Paging, PersonResource, PersonView, Tally, favorite_names};
use larafin_scoped::Scoped;
use larafin_settings::server_id;

use crate::requests::favorite_uuids;

/// The credit filters of `/persons`.
#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PersonFilter {
    #[serde(default)]
    person_types: String,
    #[serde(default)]
    exclude_person_types: String,
    appears_in_item_id: Option<String>,
    is_favorite: Option<bool>,
    #[serde(default)]
    filters: String,
}

/// Person counts of `ids`: the visible items they are credited on, episodes only by their own credit.
pub(crate) async fn person_counts(user: &User, ids: &[Uuid]) -> laravel::Result<Tally> {
    let conds = vec![Item::primary_version_id.is_null(), visible(user).await?];
    let rows = conds.into_iter().fold(db::table("item_person").join("items", col("items.id").eq(col("item_person.item_id"))), |q, c| q.filter(c))
        .filter(col("item_person.person_id").is_in(ids))
        .distinct()
        .select(["item_person.person_id", "items.id", "items.kind"])
        .get::<(Uuid, Uuid, String)>().await?;
    let mut tally = Tally::new();
    for (person, _, kind) in rows {
        *tally.entry(person.simple().to_string()).or_default().entry(kind).or_default() += 1;
    }
    Ok(tally)
}

/// `GET /persons`: every person, by name, with a primary image tag when one is stored.
pub async fn persons(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(page): Query<Paging>, Query(filter): Query<PersonFilter>, Query(shape): Query<Shape>) -> laravel::Result<Scoped<PersonView, Page<PersonResource>>> {
    let user = choice.user(me).await?;
    let favorites = favorite_names(&user).await?;
    let mut base = Person::query();
    let credited = |c: db::Condition| Person::id.is_in(db::table("item_person").select(["person_id"]).filter(c));
    let (types, excluded) = (larafin_media_source::csv(&filter.person_types), larafin_media_source::csv(&filter.exclude_person_types));
    if !types.is_empty() {
        base = base.filter(credited(col("kind").is_in(types)));
    }
    if !excluded.is_empty() {
        base = base.filter(credited(col("kind").is_not_in(excluded)));
    }
    if let Some(item) = filter.appears_in_item_id.as_deref().and_then(parse_id) {
        base = base.filter(credited(col("item_id").eq(item)));
    }
    let favorite = filter.is_favorite.or(larafin_media_source::csv(&filter.filters).iter().any(|f| f == "IsFavorite").then_some(true));
    if let Some(favorite) = favorite {
        let ids = favorite_uuids(&favorites);
        base = base.filter(if favorite { Person::id.is_in(ids) } else { Person::id.is_not_in(ids) });
    }
    if restricted(&user) {
        base = base.filter(credited(col("item_id").is_in(Item::query().filter(visible(&user).await?).select_column(Item::id))));
    }
    if let Some(term) = page.search_term.as_deref() {
        base = base.filter(Person::search_name.contains(Item::search_key(term)));
    }
    if let Some(prefix) = page.name_starts_with.as_deref().filter(|p| !p.is_empty()) {
        base = base.filter(Person::name.starts_with(prefix));
    }
    if let Some(bound) = page.name_less_than.as_deref().filter(|n| !n.is_empty()) {
        base = base.filter(Person::sort_name.lt(bound.to_lowercase()));
    }
    if let Some(bound) = page.name_starts_with_or_greater.as_deref().filter(|n| !n.is_empty()) {
        base = base.filter(Person::sort_name.ge(bound.to_lowercase()));
    }
    // Items nest library > series > season > episode and an episode carries its series: these reach every descendant.
    if let Some(parent) = page.parent_id.as_deref().and_then(parse_id) {
        let under = Item::query().filter(Item::parent_id.eq(parent) | Item::series_id.eq(parent) | Item::library_id.eq(parent)).select_column(Item::id);
        base = base.filter(Person::id.is_in(db::table("item_person").select(["person_id"]).filter(col("item_id").is_in(under))));
    }
    let counted = base.clone();
    let start_index = page.start_index;
    let found = base.order_by(Person::sort_name).order_by(Person::id).offset(start_index);
    let people = match page.limit {
        Some(limit) => found.limit(limit),
        None => found,
    }
    .get()
    .await?;
    let total_record_count = larafin_item_resources::total_for(&shape, &counted, start_index, page.limit, people.len()).await?;
    let ids: Vec<Uuid> = people.iter().map(|p| p.id).collect();
    let tally = if shape.has("ItemCounts") { Some(person_counts(&user, &ids).await?) } else { None };
    let view = PersonView { server_id: server_id().to_owned(), favorites, user_data: shape.user_data(), tally };
    Ok(Scoped(view, Page { items: people.into_iter().map(PersonResource).collect(), total_record_count, start_index, owner_id: None }))
}

/// `GET /persons/{name}`: one person, or 404.
pub async fn person(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Params(name): Params<String>) -> laravel::Result<Scoped<PersonView, PersonResource>> {
    let user = choice.user(me).await?;
    let person = Person::query().filter(Person::name.eq(name)).first_or_fail().await?;
    let view = PersonView { server_id: server_id().to_owned(), favorites: favorite_names(&user).await?, user_data: true, tally: None };
    Ok(Scoped(view, PersonResource(person)))
}
