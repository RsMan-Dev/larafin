//! The distinct values of fields among a search's matches, counted by the engine: `None` where SQL must answer.

use std::collections::BTreeMap;

use laravel::search::Query;
use serde_json::{Value as Json, json};

use crate::api_access::visible_engine;
use crate::conditions::engine_conditions;
use crate::playlists::readable;
use crate::query::ItemQuery;
use crate::search::engine_driver;
use larafin_db::{Item, User};

/// Whether the configured engine counts facets; SQL answers otherwise.
pub(crate) fn counts() -> bool {
    matches!(engine_driver().as_str(), "embedded" | "meilisearch" | "typesense")
}

/// Turns an engine's raw facet answer into one field's values.
pub(crate) type Reader = fn(&Json, &str) -> Vec<String>;

/// The distinct values of `fields` among the documents `search` matches, sorted by field.
pub(crate) async fn facets(search: Query<Item>, fields: &[&str]) -> laravel::Result<Option<BTreeMap<String, Vec<String>>>> {
    let (raw, read): (Json, Reader) = match engine_driver().as_str() {
        // Meilisearch answers as the embedded engine; its index settings raise `maxValuesPerFacet` to every value.
        "embedded" | "meilisearch" => (search.limit(0).options(json!({ "facets": fields })).raw().await?, distribution),
        "typesense" => (search.limit(0).options(json!({ "facet_by": fields.join(","), "max_facet_values": 100_000 })).raw().await?, typesense_counts),
        _ => return Ok(None),
    };
    Ok(Some(fields.iter().map(|field| {
        let mut values = read(&raw, field);
        values.sort_unstable();
        (field.to_string(), values)
    }).collect()))
}

/// The values of `field` in an embedded or Meilisearch `facetDistribution`, or none when it has no such facet.
pub(crate) fn distribution(raw: &Json, field: &str) -> Vec<String> {
    raw["facetDistribution"][field].as_object().map(|counts| counts.keys().cloned().collect()).unwrap_or_default()
}

/// The values of `field` in a Typesense `facet_counts`, or none when it has no such facet.
pub(crate) fn typesense_counts(raw: &Json, field: &str) -> Vec<String> {
    raw["facet_counts"].as_array().into_iter().flatten()
        .find(|facet| facet["field_name"] == field)
        .and_then(|facet| facet["counts"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|count| count["value"].as_str().map(str::to_owned))
        .collect()
}

/// The distinct values of `fields` among the items `user` may read that match `query`, counted by the engine; `None`
/// when the query or the engine can't count them, and SQL answers.
pub async fn engine_facets(user: &User, query: &ItemQuery, fields: &[&str]) -> laravel::Result<Option<BTreeMap<String, Vec<String>>>> {
    if query.search_term.is_some() || !counts() {
        return Ok(None);
    }
    let Some(mut conds) = engine_conditions(user, query).await? else { return Ok(None) };
    conds.push(if crate::api_access::restricted(user) { visible_engine(user).await? } else { readable(user).await? });
    let search = conds.into_iter().fold(Item::search(""), |search, c| search.filter(c));
    facets(search, fields).await
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{distribution, typesense_counts};

    #[test]
    fn reads_the_embedded_and_typesense_facet_shapes() {
        let embedded = json!({ "keys": [], "total": 0, "facetDistribution": { "genres": { "Drama": 2, "Crime": 1 }, "year": { "2024": 1 } } });
        let mut genres = distribution(&embedded, "genres");
        genres.sort();
        assert_eq!(genres, ["Crime", "Drama"]);
        assert!(distribution(&embedded, "studios").is_empty());

        let typesense = json!({ "found": 2, "facet_counts": [
            { "field_name": "studios", "counts": [{ "value": "Pixar", "count": 2 }] },
            { "field_name": "tags", "counts": [] }
        ] });
        assert_eq!(typesense_counts(&typesense, "studios"), ["Pixar"]);
        assert!(typesense_counts(&typesense, "tags").is_empty());
        assert!(typesense_counts(&typesense, "genres").is_empty());
    }
}
