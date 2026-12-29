use std::cmp::Reverse;

use laravel::config::Section;
use laravel::prelude::*;
use serde::Serialize;

use larafin_db::User;
use larafin_json::Json;
use larafin_metadata::language;
use larafin_settings::Tmdb;

use crate::lookup::visible_by_id;
use crate::pictures::provider_images;
use crate::providers::{Provider, provider_list};
use crate::remote_image::RemoteImage;

#[laravel::query]
#[derive(schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RemoteImageQuery {
    r#type: Option<String>,
    #[serde(default)]
    start_index: usize,
    limit: Option<usize>,
    provider_name: Option<String>,
    #[serde(default)]
    include_all_languages: bool,
}

/// `GET /items/{id}/remote_images`: the pictures of the item's providers, filtered, sorted and paged.
pub async fn images(Authenticated(user): Authenticated<User>, Params(id): Params<String>, Query(q): Query<RemoteImageQuery>, tmdb: Section<Tmdb>) -> laravel::Result<Json<RemoteImages>> {
    let item = visible_by_id(&id, &user).await?;
    let preferred = language().await?;
    let kind = q.r#type.as_deref();
    let providers = provider_list(&item.kind);
    let mut list = Vec::new();
    for provider in providers.iter().filter(|p| supports(p, kind) && q.provider_name.as_deref().is_none_or(|n| n.eq_ignore_ascii_case(p.name))) {
        match provider_images(provider.name, &item, &tmdb, &preferred).await {
            Ok(found) => list.extend(found),
            Err(e) => tracing::warn!(provider = provider.name, error = ?e, "remote images skipped"),
        }
    }
    let all = q.include_all_languages;
    list.retain(|i| {
        let language = i.language.as_deref().unwrap_or_default();
        kind.is_none_or(|t| i.kind == t) && (all || language.is_empty() || language.eq_ignore_ascii_case(&preferred) || language.eq_ignore_ascii_case("en"))
    });
    list.sort_by_key(|i| {
        let rating = (i.community_rating.unwrap_or(0.0) * 10.0).round() as i64;
        (Reverse(language_rank(i.language.as_deref().unwrap_or_default(), &preferred)), Reverse(rating), Reverse(i.vote_count.unwrap_or(0)))
    });
    let total = list.len();
    let images = list.into_iter().skip(q.start_index).take(q.limit.unwrap_or(usize::MAX)).collect();
    let providers = providers.iter().filter(|p| supports(p, kind)).map(|p| p.name).collect();
    Ok(Json(RemoteImages { images, total_record_count: total, providers }))
}

fn supports(provider: &Provider, kind: Option<&str>) -> bool {
    kind.is_none_or(|t| provider.supported_images.contains(&t))
}

/// Sorts a picture in the metadata language first, then English, then the ones without language.
fn language_rank(language: &str, preferred: &str) -> u8 {
    if language.eq_ignore_ascii_case(preferred) {
        4
    } else if language.eq_ignore_ascii_case("en") {
        3
    } else if language.is_empty() {
        2
    } else {
        0
    }
}

#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "PascalCase")]
pub struct RemoteImages {
    images: Vec<RemoteImage>,
    total_record_count: usize,
    providers: Vec<&'static str>,
}
