//! The metadata editor of jellyfin-web: an admin edits one item; deleting stays off (`enable_content_deletion` is false), since files are not ours to remove.

use laravel::model::create;
use laravel::prelude::*;
use laravel::time::civil::Date;
use serde_json::{Value, json};

use crate::jellyfin::pascal::Pascal;
use crate::jellyfin::resources::parse_id;
use crate::models::{Genre, Item, User};
use crate::policies::AdminPolicy;

/// The fields of the client's item the editor can change; the client sends the whole item back.
#[laravel::input]
#[serde(rename_all = "PascalCase")]
pub struct ItemInput {
    name: Option<String>,
    forced_sort_name: Option<String>,
    original_title: Option<String>,
    overview: Option<String>,
    #[serde(default)]
    taglines: Vec<String>,
    production_year: Option<i32>,
    premiere_date: Option<String>,
    end_date: Option<String>,
    index_number: Option<i32>,
    parent_index_number: Option<i32>,
    community_rating: Option<f64>,
    critic_rating: Option<f64>,
    official_rating: Option<String>,
    #[serde(default)]
    genres: Vec<String>,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    studios: Vec<Value>,
    provider_ids: Option<Value>,
}

fn date(text: Option<&str>) -> Option<Date> {
    text?.get(..10)?.parse().ok()
}

fn blank(text: Option<String>) -> Option<String> {
    text.filter(|t| !t.trim().is_empty())
}

async fn editable(user: &User, id: &str) -> laravel::Result<Item> {
    user.authorize(AdminPolicy::manage, ()).await?;
    Item::find(parse_id(id).or_abort(404)?).await?.or_abort(404)
}

/// `POST /items/{id}`: people are not editable here.
pub async fn update(Authenticated(user): Authenticated<User>, Params(id): Params<String>, request: Request) -> laravel::Result<StatusCode> {
    let mut item = editable(&user, &id).await?;
    let input: ItemInput = request.parse()?;
    let name = blank(input.name).unwrap_or_else(|| item.name.clone());
    let sort_name = blank(input.forced_sort_name).unwrap_or_else(|| name.to_lowercase());
    let studios: Vec<&str> = input.studios.iter().filter_map(|s| s["Name"].as_str()).collect();
    item.update()
        .name(name)
        .sort_name(sort_name)
        .original_title(blank(input.original_title))
        .overview(blank(input.overview))
        .tagline(input.taglines.into_iter().next())
        .year(input.production_year)
        .premiere_date(date(input.premiere_date.as_deref()))
        .end_date(date(input.end_date.as_deref()))
        .index_number(input.index_number)
        .parent_index_number(input.parent_index_number)
        .community_rating(input.community_rating)
        .critic_rating(input.critic_rating)
        .official_rating(blank(input.official_rating))
        .tags(Some(json!(input.tags)))
        .studios(Some(json!(studios)))
        .provider_ids(input.provider_ids)
        .await?;
    let mut genres = Vec::new();
    for name in input.genres.iter().map(|g| g.trim()).filter(|g| !g.is_empty()) {
        let genre = match Genre::first_where(Genre::name.eq(name)).await? {
            Some(genre) => genre,
            None => create!(Genre { name: name }).await?,
        };
        genres.push(genre.id);
    }
    item.genres().sync(genres).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /items/{id}/metadata_editor`: no remote providers, so no external ids or content types to offer.
pub async fn editor(Authenticated(user): Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Json<Pascal<Value>>> {
    editable(&user, &id).await?;
    let ratings: Vec<Value> = ["G", "PG", "PG-13", "R", "NC-17", "TV-Y", "TV-G", "TV-PG", "TV-14", "TV-MA"].iter().map(|r| json!({ "name": r, "value": 0 })).collect();
    Ok(Json(Pascal(json!({ "parental_rating_options": ratings, "countries": [], "cultures": [], "external_id_infos": [], "content_type_options": [] }))))
}

