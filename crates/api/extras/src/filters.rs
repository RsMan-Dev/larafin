use laravel::prelude::*;
use serde::Serialize;

use larafin_accounts::UserChoice;
use larafin_db::{Genre, Item, LazyJson, User};
use larafin_item_query::{ItemQuery, conditions, engine_facets};
use larafin_json::Json;

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct GenreRef {
    name: String,
    id: String,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct GenreFilters {
    genres: Vec<GenreRef>,
    tags: Vec<String>,
    years: Vec<i32>,
    official_ratings: Vec<String>,
    audio_languages: Vec<LanguageRef>,
    subtitle_languages: Vec<LanguageRef>,
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct LanguageRef {
    name: String,
    value: String,
}

/// `GET /items/filters2`: genres with their ids, and the audio and subtitle languages of the matching items.
pub async fn filters2(Authenticated(me): Authenticated<User>, Query(choice): Query<UserChoice>, Query(query): Query<ItemQuery>) -> laravel::Result<Json<GenreFilters>> {
    let user = choice.user(me).await?;
    let matching = conditions(&user, &query).await?.into_iter().fold(Item::query(), |q, c| q.filter(c));
    // shortcut: years and ratings read SQL over the SQL conditions, so an engine-only filter can widen them, until the engine indexes them as facets.
    let mut years: Vec<i32> = matching.clone().filter(Item::year.gt(0)).pluck(Item::year).await?.into_iter().flatten().collect();
    years.sort_unstable();
    years.dedup();
    let mut official_ratings: Vec<String> = matching.clone().filter(Item::official_rating.ne("")).pluck(Item::official_rating).await?.into_iter().flatten().collect();
    official_ratings.sort_unstable();
    official_ratings.dedup();
    let (tags, genres, audio, subtitle) = match engine_facets(&user, &query, &["genres", "tags", "audio_languages", "subtitle_languages"]).await? {
        Some(mut facets) => {
            let tags = larafin_names::distinct_tags(facets.remove("tags").unwrap_or_default().iter().map(String::as_str));
            let genres = Genre::query().filter(Genre::name.is_in(facets.remove("genres").unwrap_or_default())).order_by(Genre::name).get().await?;
            (tags, genres, facets.remove("audio_languages").unwrap_or_default(), facets.remove("subtitle_languages").unwrap_or_default())
        }
        None => {
            let tag_lists: Vec<Option<LazyJson<Vec<String>>>> = matching.clone().filter(!Item::tags.is_null()).pluck(Item::tags).await?;
            let tags = larafin_names::distinct_tags(tag_lists.iter().flatten().flat_map(|list| list.iter()).map(String::as_str));
            let audio: Vec<Option<LazyJson<Vec<String>>>> = matching.clone().filter(!Item::audio_languages.is_null()).pluck(Item::audio_languages).await?;
            let subtitle: Vec<Option<LazyJson<Vec<String>>>> = matching.clone().filter(!Item::subtitle_languages.is_null()).pluck(Item::subtitle_languages).await?;
            let codes = |lists: Vec<Option<LazyJson<Vec<String>>>>| lists.iter().flatten().flat_map(|list| list.iter()).cloned().collect::<Vec<String>>();
            (tags, Genre::query().filter(larafin_names::tagging(matching, &query)).order_by(Genre::name).get().await?, codes(audio), codes(subtitle))
        }
    };
    let genres = genres.into_iter().map(|g| GenreRef { name: g.name, id: g.id.simple().to_string() }).collect();
    // Jellyfin names languages from its ISO 639-2 table in English, only for video types; "und" stands for none.
    let kinds = query.include_item_types.as_deref().unwrap_or("");
    let with_languages = ["Movie", "Series", "Season", "Episode"].iter().any(|k| larafin_media_source::csv(kinds).iter().any(|t| t == *k));
    let languages = |mut codes: Vec<String>| {
        if !with_languages {
            return Vec::new();
        }
        codes.sort_unstable();
        codes.dedup();
        let mut found: Vec<LanguageRef> = codes.into_iter().map(|code| {
            let name = larafin_media_source::english_name(&code).map_or_else(|| code.clone(), |n| format!("{n} ({code})"));
            LanguageRef { name, value: code }
        }).collect();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        found
    };
    Ok(Json(GenreFilters { genres, tags, years, official_ratings, audio_languages: languages(audio), subtitle_languages: languages(subtitle) }))
}
