//! Applies a TheMovieDb match to an item: its names, dates, studios, trailers, genres, cast and pictures.

use std::collections::{BTreeMap, HashSet};

use laravel::db;
use serde_json::Value;

use larafin_db::{Item, LazyJson, Trailer};
use larafin_settings::Tmdb;

use super::client::{fetch, image, year};
use super::people::people;
use crate::pictures::download_into;

/// The item's own value when `keep` and it has one (a local NFO wins), else the provider's.
fn kept<T>(keep: bool, own: Option<T>, found: Option<T>) -> Option<T> {
    if keep { own.or(found) } else { found }
}

/// TMDB's alternative titles then its translated titles, in TMDB's order, without blanks nor the key of `name` or `original_title`.
fn alternative_titles(found: &Value, name: &str, original_title: Option<&str>) -> Vec<String> {
    let mut seen = HashSet::from([Item::search_key(name)]);
    seen.extend(original_title.map(Item::search_key));
    let alternative = &found["alternative_titles"];
    let listed = alternative["titles"].as_array().or_else(|| alternative["results"].as_array());
    let translated = found["translations"]["translations"].as_array();
    listed.into_iter().flatten().filter_map(|t| t["title"].as_str())
        .chain(translated.into_iter().flatten().filter_map(|t| t["data"]["title"].as_str().or(t["data"]["name"].as_str())))
        .filter(|t| {
            let key = Item::search_key(t);
            !key.is_empty() && seen.insert(key)
        })
        .map(str::to_owned)
        .collect()
}

/// A TMDB match's details, cast and images written to the item; shared by `apply`, the refresh and the scan jobs.
/// With `keep` (a local NFO file), the item's own values win and its name is kept.
// Value: a TMDB response read field by field, most of them optional.
pub async fn apply_details(item: &mut Item, tmdb: &Tmdb, path: &str, tmdb_id: &str, language: String, replace_images: bool, keep: bool) -> laravel::Result<()> {
    let rules = larafin_db::current_sort_rules().await?;
    let lang2: String = language.chars().take(2).collect();
    let query = [("language", language), ("append_to_response", "external_ids,credits,videos,alternative_titles,translations".into()), ("include_video_language", format!("{lang2},en,null"))];
    let found = fetch(tmdb, &format!("{path}/{tmdb_id}"), &query).await?;
    let date = found.get("release_date").or(found.get("first_air_date")).cloned().unwrap_or(Value::Null);
    let premiere: Option<laravel::time::civil::Date> = date.as_str().and_then(|d| d.parse().ok());
    let mut ids = item.provider_ids.clone().map(|ids| ids.value().clone()).unwrap_or_default();
    ids.insert("Tmdb".into(), tmdb_id.into());
    if let Some(imdb) = found["external_ids"]["imdb_id"].as_str().or(found["imdb_id"].as_str()).filter(|i| !i.is_empty()) {
        ids.insert("Imdb".into(), imdb.into());
    }
    let name = if keep || item.locked("Name") { item.name.clone() } else { found.get("title").or(found.get("name")).and_then(Value::as_str).unwrap_or(&item.name).to_owned() };
    let studios: Vec<String> = found.get("production_companies").or(found.get("networks")).and_then(Value::as_array).into_iter().flatten().filter_map(|c| c["name"].as_str().map(str::to_owned)).collect();
    let studios = if item.locked("Studios") || (keep && item.studios.as_ref().is_some_and(|s| !s.is_empty())) { item.studios.clone() } else { Some(LazyJson::from(studios)) };
    let runtime = if item.locked("Runtime") { item.runtime_seconds } else { item.runtime_seconds.or(found["runtime"].as_i64().map(|m| m as i32 * 60)) };
    let sort_name = if keep || item.locked("Name") { item.sort_name.clone() } else { rules.key_of(&item.kind, &name, item.parent_index_number, item.index_number) };
    let original_title = kept(keep, item.original_title.clone(), found.get("original_title").or(found.get("original_name")).and_then(Value::as_str).map(str::to_owned));
    let original_language = kept(keep, item.original_language.clone(), found["original_language"].as_str().filter(|l| !l.is_empty()).map(str::to_owned));
    let overview = if item.locked("Overview") { item.overview.clone() } else { kept(keep, item.overview.clone(), found["overview"].as_str().filter(|o| !o.is_empty()).map(str::to_owned)) };
    let tagline = kept(keep, item.tagline.clone(), found["tagline"].as_str().filter(|t| !t.is_empty()).map(str::to_owned));
    let release_year = kept(keep, item.year, year(&date));
    let premiere = kept(keep, item.premiere_date, premiere);
    let rating = kept(keep, item.community_rating, found["vote_average"].as_f64().filter(|r| *r > 0.0));
    let videos: &[Value] = found["videos"]["results"].as_array().map_or(&[], Vec::as_slice);
    let youtube = |kind: &str| -> Vec<Trailer> {
        videos.iter().filter(|v| v["site"] == "YouTube" && v["type"] == kind).filter_map(|v| Some(Trailer { url: format!("https://www.youtube.com/watch?v={}", v["key"].as_str()?), name: v["name"].as_str().map(str::to_owned), language: v["iso_639_1"].as_str().map(str::to_owned) })).collect()
    };
    let mut found_trailers = youtube("Trailer");
    if found_trailers.is_empty() {
        found_trailers = youtube("Teaser");
    }
    let has_trailers = item.remote_trailers.as_ref().is_some_and(|t| !t.is_empty());
    let remote_trailers = if item.locked("RemoteTrailers") || (keep && has_trailers) || found_trailers.is_empty() { item.remote_trailers.clone() } else { Some(LazyJson::from(found_trailers)) };
    let titles = alternative_titles(&found, &name, original_title.as_deref());
    let alternative = if item.locked("Name") { item.alternative_titles.clone() } else { kept(keep, item.alternative_titles.clone().filter(|t| !t.is_empty()), Some(LazyJson::from(titles))) };
    item.update()
        .remote_trailers(remote_trailers)
        .alternative_titles(alternative)
        .sort_name(sort_name)
        .name(name)
        .original_title(original_title)
        .original_language(original_language)
        .overview(overview)
        .tagline(tagline)
        .year(release_year)
        .premiere_date(premiere)
        .community_rating(rating)
        .runtime_seconds(runtime)
        .studios(studios)
        .provider_ids(Some(LazyJson::from(ids.clone())))
        .await?;
    let genres: Vec<String> = found["genres"].as_array().into_iter().flatten().filter_map(|g| g["name"].as_str().map(str::to_owned)).collect();
    if !item.locked("Genres") && (!keep || !db::table("genre_item").filter(db::col("item_id").eq(item.id)).exists().await?) {
        crate::edit::sync_genres(item, &genres).await?;
    }
    if !item.locked("Cast") && (!keep || !db::table("item_person").filter(db::col("item_id").eq(item.id)).exists().await?) {
        people(item, &found, replace_images).await?;
    }
    for (kind, file) in [("Primary", &found["poster_path"]), ("Backdrop", &found["backdrop_path"])] {
        if let (Some(url), true) = (image(file, "original").as_deref(), replace_images || !item.has_picture(kind)) {
            download_into(item, kind, url).await?;
        }
    }
    Ok(())
}

/// A season's overview, air date and poster from its series' TMDB id; its name stays.
// Value: a TMDB response read field by field, most of them optional.
pub async fn season_details(item: &mut Item, tmdb: &Tmdb, series_tmdb_id: &str, language: String, keep: bool) -> laravel::Result<()> {
    let Some(number) = item.index_number else { return Ok(()) };
    let found = fetch(tmdb, &format!("tv/{series_tmdb_id}/season/{number}"), &[("language", language)]).await?;
    let date = &found["air_date"];
    let premiere: Option<laravel::time::civil::Date> = date.as_str().and_then(|d| d.parse().ok());
    let overview = if item.locked("Overview") { item.overview.clone() } else { kept(keep, item.overview.clone(), found["overview"].as_str().filter(|o| !o.is_empty()).map(str::to_owned)) };
    let (premiere, release_year) = (kept(keep, item.premiere_date, premiere), kept(keep, item.year, year(date)));
    item.update().overview(overview).premiere_date(premiere).year(release_year).await?;
    if let (Some(url), false) = (image(&found["poster_path"], "original"), item.has_picture("Primary")) {
        download_into(item, "Primary", &url).await?;
    }
    Ok(())
}

/// An episode's name, overview, air date, rating, TMDB id and still from its series' TMDB id.
// Value: a TMDB response read field by field, most of them optional.
pub async fn episode_details(item: &mut Item, tmdb: &Tmdb, series_tmdb_id: &str, language: String, keep: bool) -> laravel::Result<()> {
    let rules = larafin_db::current_sort_rules().await?;
    let (Some(season), Some(number)) = (item.parent_index_number, item.index_number) else { return Ok(()) };
    let found = fetch(tmdb, &format!("tv/{series_tmdb_id}/season/{season}/episode/{number}"), &[("language", language)]).await?;
    let date = &found["air_date"];
    let premiere: Option<laravel::time::civil::Date> = date.as_str().and_then(|d| d.parse().ok());
    let name = match found["name"].as_str().filter(|n| !n.is_empty()) {
        Some(name) if !keep && !item.locked("Name") => name.to_owned(),
        _ => item.name.clone(),
    };
    let sort_name = if keep || item.locked("Name") { item.sort_name.clone() } else { rules.key_of("Episode", &name, item.parent_index_number, item.index_number) };
    let overview = kept(keep, item.overview.clone(), found["overview"].as_str().filter(|o| !o.is_empty()).map(str::to_owned));
    let mut ids = item.provider_ids.clone().map(|ids| ids.value().clone()).unwrap_or_default();
    if let Some(id) = found["id"].as_i64() {
        ids.insert("Tmdb".into(), id.to_string());
    }
    let (premiere, release_year) = (kept(keep, item.premiere_date, premiere), kept(keep, item.year, year(date)));
    let rating = kept(keep, item.community_rating, found["vote_average"].as_f64().filter(|r| *r > 0.0));
    item.update()
        .name(name)
        .sort_name(sort_name)
        .overview(overview)
        .premiere_date(premiere)
        .year(release_year)
        .community_rating(rating)
        .provider_ids(Some(LazyJson::from(ids.clone())))
        .await?;
    if let (Some(url), false) = (image(&found["still_path"], "original"), item.has_picture("Primary")) {
        download_into(item, "Primary", &url).await?;
    }
    Ok(())
}

/// The TMDb id of an item: its own, else the movie its IMDb id finds.
pub async fn tmdb_id_of(tmdb: &Tmdb, path: &str, ids: Option<&BTreeMap<String, String>>) -> laravel::Result<Option<String>> {
    if let Some(id) = ids.and_then(|p| p.get("Tmdb")) {
        return Ok(Some(id.clone()));
    }
    let Some(imdb) = ids.and_then(|p| p.get("Imdb")).filter(|_| path == "movie") else { return Ok(None) };
    let found = fetch(tmdb, &format!("find/{imdb}"), &[("external_source", "imdb_id".into())]).await?;
    Ok(found["movie_results"][0]["id"].as_i64().map(|i| i.to_string()))
}

