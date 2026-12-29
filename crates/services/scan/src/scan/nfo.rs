//! What a NFO says over an item: its names, dates, genres, studios, ids, trailer and cast.

use std::collections::{BTreeMap, HashSet};

use laravel::model::update;

use super::people::attach_cast;
use larafin_db::{Item, LazyJson, Trailer, media_file};
use larafin_metadata::sync_genres;
use larafin_nfo::{Nfo, read_nfo};

/// Writes what a NFO says over an item, with its genres, studios and cast. Without a NFO the item is returned as it is.
pub(crate) async fn apply_nfo(mut item: Item, nfo: Option<Nfo>) -> laravel::Result<Item> {
    let rules = larafin_db::current_sort_rules().await?;
    if item.lock_data {
        return Ok(item);
    }
    let Some(nfo) = nfo else { return Ok(item) };
    let name = nfo.title.clone().unwrap_or_else(|| item.name.clone());
    let sort_name = match &nfo.sort_title {
        Some(forced) => rules.key(forced),
        None => rules.key_of(&item.kind, &name, item.parent_index_number, item.index_number),
    };
    let year = nfo.year.or(item.year);
    let premiere = nfo.premiere.or(item.premiere_date);
    let runtime = nfo.runtime_minutes.map(|m| m * 60).or(item.runtime_seconds);
    let studios = (!nfo.studios.is_empty()).then(|| LazyJson::from(nfo.studios.clone()));
    let provider_ids = (!nfo.provider_ids.is_empty()).then(|| LazyJson::from(nfo.provider_ids.iter().cloned().collect::<BTreeMap<_, _>>()));
    let trailers = item.remote_trailers.take().or_else(|| nfo.trailer.map(|url| LazyJson::from(vec![Trailer { url, name: Some("Trailer".to_owned()), language: None }])));
    update!(item { name: name, sort_name: sort_name, year: year, premiere_date: premiere, runtime_seconds: runtime, original_title: nfo.original_title, original_language: nfo.original_language, overview: nfo.overview, tagline: nfo.tagline, community_rating: nfo.rating, official_rating: nfo.official_rating, studios: studios, provider_ids: provider_ids, remote_trailers: trailers, airs_before_season: nfo.airs_before_season, airs_after_season: nfo.airs_after_season, airs_before_episode: nfo.airs_before_episode }).await?;
    sync_genres(&item, &nfo.genres).await?;
    attach_cast(&item, &nfo.actors).await?;
    Ok(item)
}

/// The first of `names` that the disk lists, read as a NFO file.
pub(crate) fn read_nfo_in(listed: &HashSet<&str>, names: &[String]) -> Option<Nfo> {
    let name = names.iter().find(|n| listed.contains(n.as_str()))?;
    read_nfo(&media_file(name).ok()?)
}
