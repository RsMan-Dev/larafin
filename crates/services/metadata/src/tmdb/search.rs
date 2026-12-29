//! TheMovieDb's matches for a remote search: by its TMDB id, else by its IMDb or TVDB id, else by name.

use std::collections::BTreeMap;

use serde_json::Value;

use larafin_settings::Tmdb;

use super::client::{fetch, image, path, year};
use crate::remote_search::{RemoteSearchResult, SearchInfo, id, premiere, tmdb_id};

/// TheMovieDb matches: by its TMDB id, else by its IMDb or TVDB id (movies and series), else by name.
pub async fn tmdb_search(kind: &str, tmdb: &Tmdb, info: &SearchInfo, language: &str) -> laravel::Result<Vec<RemoteSearchResult>> {
    let Some(path) = path(kind) else { return Ok(vec![]) };
    if let Some(id) = tmdb_id(&info.provider_ids) {
        let query = [("language", language.to_owned()), ("append_to_response", "external_ids".into())];
        let found = fetch(tmdb, &format!("{path}/{id}"), &query).await?;
        return Ok(vec![tmdb_result(&found, kind)]);
    }
    if matches!(kind, "Movie" | "Series") {
        let list = if kind == "Movie" { "movie_results" } else { "tv_results" };
        for (key, source) in [("Imdb", "imdb_id"), ("Tvdb", "tvdb_id")] {
            let Some(ext) = id(&info.provider_ids, key).filter(|e| e.bytes().all(|b| b.is_ascii_alphanumeric())) else { continue };
            let query = [("external_source", source.to_owned()), ("language", language.to_owned())];
            let found = fetch(tmdb, &format!("find/{ext}"), &query).await?;
            return Ok(found[list].as_array().into_iter().flatten().map(|v| {
                let mut r = tmdb_result(v, kind);
                if key == "Imdb" {
                    r.provider_ids.insert("Imdb".into(), ext.into());
                }
                r
            }).collect());
        }
    }
    let Some(name) = info.name.as_deref().map(str::trim).filter(|n| !n.is_empty()) else { return Ok(vec![]) };
    let mut query = vec![("query", name.to_owned()), ("language", language.to_owned())];
    if let (Some(year), "Movie") = (info.year, kind) {
        query.push(("year", year.to_string()));
    }
    let found = fetch(tmdb, &format!("search/{path}"), &query).await?;
    Ok(found["results"].as_array().into_iter().flatten().map(|v| tmdb_result(v, kind)).collect())
}

/// A TMDB movie, series, collection or person as a match; the ids it has are kept, the images are the original ones.
fn tmdb_result(found: &Value, kind: &str) -> RemoteSearchResult {
    let date = found.get("release_date").or(found.get("first_air_date")).unwrap_or(&Value::Null);
    let picture = found.get("poster_path").or(found.get("profile_path")).unwrap_or(&Value::Null);
    let mut provider_ids = BTreeMap::from([("Tmdb".to_owned(), found["id"].to_string())]);
    if let Some(imdb) = found["imdb_id"].as_str().or(found["external_ids"]["imdb_id"].as_str()).filter(|i| !i.is_empty()) {
        provider_ids.insert("Imdb".into(), imdb.into());
    }
    if let (true, Some(tvdb)) = (kind == "Series", found["external_ids"]["tvdb_id"].as_i64()) {
        provider_ids.insert("Tvdb".into(), tvdb.to_string());
    }
    RemoteSearchResult {
        name: found.get("title").or(found.get("name")).or(found.get("original_title")).or(found.get("original_name")).and_then(Value::as_str).map(str::to_owned),
        provider_ids,
        production_year: year(date),
        premiere_date: date.as_str().and_then(premiere),
        image_url: image(picture, "original"),
        overview: if kind == "BoxSet" { None } else { found["overview"].as_str().or(found["biography"].as_str()).map(str::to_owned) },
        ..Default::default()
    }
}

