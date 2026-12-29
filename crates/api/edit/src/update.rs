use std::collections::BTreeMap;

use laravel::http::NoContent;
use laravel::prelude::*;
use laravel::time::civil::Date;
use laravel::validation::Valid;

use larafin_db::{AdminPolicy, Item, LazyJson, User};
use larafin_ids::parse_id;
use larafin_metadata::{descendants, sync_genres};

/// The fields of the client's item the editor can change; the client sends the whole item back.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub struct ItemInput {
    name: Option<String>,
    forced_sort_name: Option<String>,
    original_title: Option<String>,
    original_language: Option<String>,
    overview: Option<String>,
    #[serde(default)]
    taglines: Vec<String>,
    production_year: Option<i32>,
    premiere_date: Option<String>,
    end_date: Option<String>,
    status: Option<String>,
    index_number: Option<i32>,
    parent_index_number: Option<i32>,
    display_order: Option<String>,
    community_rating: Option<f64>,
    critic_rating: Option<f64>,
    official_rating: Option<String>,
    #[serde(default)]
    genres: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    studios: Vec<larafin_configuration::NameGuidPair>,
    provider_ids: Option<BTreeMap<String, String>>,
    lock_data: Option<bool>,
    locked_fields: Option<Vec<String>>,
    people: Option<Vec<PersonInput>>,
}

/// A person of the editor's list: Jellyfin's `UpdatePeople` keeps only the name, role and kind.
#[laravel::input]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
#[validate(anyone)]
pub(crate) struct PersonInput {
    name: Option<String>,
    role: Option<String>,
    r#type: Option<String>,
}

/// Jellyfin's `PersonKind` names; another value is `Unknown`, as its enum parsing leaves it.
const PERSON_KINDS: [&str; 25] = [
    "Unknown", "Actor", "Director", "Composer", "Writer", "GuestStar", "Producer", "Conductor", "Lyricist", "Arranger", "Engineer", "Mixer",
    "Remixer", "Creator", "Artist", "AlbumArtist", "Author", "Illustrator", "Penciller", "Inker", "Colorist", "Letterer", "CoverArtist", "Editor", "Translator",
];

fn date(text: Option<&str>) -> Option<Date> {
    text?.get(..10)?.parse().ok()
}

fn blank(text: Option<String>) -> Option<String> {
    text.filter(|t| !t.trim().is_empty())
}

pub(crate) async fn editable(user: &User, id: &str) -> laravel::Result<Item> {
    user.authorize(AdminPolicy::manage, ()).await?;
    Item::find(parse_id(id).or_abort(404)?).await?.or_abort(404)
}

/// `POST /items/{id}`: a `People` list replaces the item's people, as Jellyfin's `UpdatePeople` does.
pub async fn update(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Valid(input): Valid<ItemInput>) -> laravel::Result<NoContent> {
    let rules = larafin_db::current_sort_rules().await?;
    let mut item = editable(&user, &id).await?;
    let name = blank(input.name).unwrap_or_else(|| item.name.clone());
    let sort_name = blank(input.forced_sort_name).map_or_else(|| rules.key_of(&item.kind, &name, item.parent_index_number, item.index_number), |forced| rules.key(&forced));
    let studios: Vec<String> = input.studios.into_iter().filter_map(|s| s.name).collect();
    let lock_data = input.lock_data.unwrap_or(false);
    let locked_fields = match input.locked_fields {
        Some(fields) => Some(LazyJson::from(fields.into_iter().filter(|f| Item::LOCKABLE.contains(&f.as_str())).collect::<Vec<String>>())),
        None => item.locked_fields.clone(),
    };
    let lock_changed = lock_data != item.lock_data;
    let display_order = blank(input.display_order);
    // As Jellyfin: a series whose display order changes is refreshed in full, with its metadata replaced.
    let order_changed = item.kind == "Series" && display_order != item.display_order;
    item.update()
        .name(name)
        .sort_name(sort_name)
        .original_title(blank(input.original_title))
        .original_language(blank(input.original_language))
        .overview(blank(input.overview))
        .tagline(input.taglines.into_iter().next())
        .year(input.production_year)
        .premiere_date(date(input.premiere_date.as_deref()))
        .end_date(date(input.end_date.as_deref()))
        .status(input.status.filter(|s| matches!(s.as_str(), "Continuing" | "Ended" | "Unreleased")))
        .index_number(input.index_number)
        .parent_index_number(input.parent_index_number)
        .display_order(display_order)
        .community_rating(input.community_rating)
        .critic_rating(input.critic_rating)
        .official_rating(blank(input.official_rating))
        .tags(Some(LazyJson::from(input.tags)))
        .studios(Some(LazyJson::from(studios)))
        .provider_ids(input.provider_ids.map(LazyJson::from))
        .lock_data(lock_data)
        .locked_fields(locked_fields)
        .await?;
    if lock_changed {
        // A lock on an item reaches the children, as Jellyfin's editor does.
        let children = descendants(vec![item.id]).await?;
        if !children.is_empty() {
            Item::query().filter(Item::id.is_in(children)).update().lock_data(lock_data).await?;
        }
    }
    if order_changed {
        larafin_jobs::RefreshItem { item_id: item.id, replace_all_metadata: true, replace_all_images: false, full_refresh: true, regenerate_trickplay: false, alone: false }.dispatch().on_queue("high").await?;
    }
    sync_genres(&item, &input.genres).await?;
    if let Some(people) = input.people {
        let people: Vec<(String, &'static str, Option<String>)> = people
            .into_iter()
            .filter_map(|p| {
                let kind = PERSON_KINDS.iter().find(|k| p.r#type.as_deref().is_some_and(|t| t.eq_ignore_ascii_case(k))).copied().unwrap_or("Unknown");
                Some((blank(p.name)?.trim().to_owned(), kind, blank(p.role)))
            })
            .collect();
        item.people().sync(Vec::<larafin_db::Person>::new()).await?;
        larafin_scan::attach_people(&item, &people).await?;
    }
    if matches!(item.kind.as_str(), "Season" | "Episode") {
        larafin_db::episode_order::rebuild(Item::id.eq(item.id)).await?;
    }
    larafin_metadata::save(item.id).await;
    Ok(NoContent)
}
