//! Our metadata written back as Jellyfin's `BaseItems` columns, `BaseItemProviders` and the `ItemValues` of genres, studios and tags:
//! the inverse of the import's reading. A column Jellyfin lacks is skipped.

use std::collections::{HashMap, HashSet};

use laravel::db::{self, IntoExpr, Values, col, values};
use laravel::str::{Uuid, uuid};
use laravel::time::civil::Date;

use crate::models::Item;

const COLUMNS: &[&str] = &[
    "Name", "SortName", "OriginalTitle", "Overview", "Tagline", "ProductionYear", "PremiereDate", "EndDate", "IndexNumber", "ParentIndexNumber", "CommunityRating", "CriticRating", "OfficialRating", "Studios", "Tags", "Genres", "DateLastRefreshed", "Album", "Data",
];

/// Replaces the metadata of our items in `items` (Jellyfin's ids by our `Uuid`), in batches of 500.
pub(super) async fn write(items: &HashMap<Uuid, String>) -> laravel::Result<u64> {
    let jellyfin = db::connection("jellyfin")?;
    let mut columns = HashSet::new();
    for &name in COLUMNS {
        if jellyfin.schema().has_column("BaseItems", name).await? {
            columns.insert(name);
        }
    }
    let (has_providers, has_values) = (jellyfin.schema().has_table("BaseItemProviders").await?, jellyfin.schema().has_table("ItemValues").await? && jellyfin.schema().has_table("ItemValuesMap").await?);
    let clean = has_values && jellyfin.schema().has_column("ItemValues", "CleanValue").await?;
    let table = |name: &str| db::table(name).connection("jellyfin");
    // Genre, studio and tag values by (Type, Value), and the ids of those types.
    let (mut by_name, mut typed): (HashMap<(i64, String), String>, HashSet<String>) = (HashMap::new(), HashSet::new());
    if has_values {
        for (id, kind, value) in table("ItemValues").select(["ItemValueId", "Type", "Value"]).get::<(String, i64, String)>().await? {
            if (2..=4).contains(&kind) {
                typed.insert(id.clone());
                by_name.insert((kind, value), id);
            }
        }
    }
    let ids: Vec<Uuid> = items.keys().copied().collect();
    let mut count = 0;
    for batch in ids.chunks(500) {
        let ours = Item::query().with(Item::genres).filter(Item::id.is_in(batch.to_vec())).get().await?;
        let texts: Vec<String> = ours.iter().map(|i| items[&i.id].clone()).collect();
        for item in &ours {
            let mut fields = Values::new();
            let genres: Vec<String> = item.genres.try_loaded().into_iter().flatten().map(|g| g.name.clone()).collect();
            let studios: Vec<String> = item.studios.as_ref().map(|s| s.value().clone()).unwrap_or_default();
            let tags: Vec<String> = item.tags.as_ref().map(|t| t.value().clone()).unwrap_or_default();
            put(&mut fields, &columns, "Name", item.name.as_str());
            put(&mut fields, &columns, "SortName", item.sort_name.as_str());
            put(&mut fields, &columns, "OriginalTitle", item.original_title.clone());
            put(&mut fields, &columns, "Overview", item.overview.clone());
            put(&mut fields, &columns, "Tagline", item.tagline.clone());
            put(&mut fields, &columns, "ProductionYear", item.year);
            put(&mut fields, &columns, "PremiereDate", stamp(item.premiere_date));
            put(&mut fields, &columns, "EndDate", stamp(item.end_date));
            put(&mut fields, &columns, "IndexNumber", item.index_number);
            put(&mut fields, &columns, "ParentIndexNumber", item.parent_index_number);
            put(&mut fields, &columns, "CommunityRating", item.community_rating);
            put(&mut fields, &columns, "CriticRating", item.critic_rating);
            put(&mut fields, &columns, "OfficialRating", item.official_rating.clone());
            put(&mut fields, &columns, "Studios", joined(&studios));
            put(&mut fields, &columns, "Tags", joined(&tags));
            put(&mut fields, &columns, "Genres", joined(&genres));
            put(&mut fields, &columns, "DateLastRefreshed", item.refreshed_at.map(|t| t.strftime("%Y-%m-%d %H:%M:%S.0000000").to_string()));
            // Only a music video's album is ours to write: an audio track's Album is Jellyfin's own.
            if item.kind == "MusicVideo" {
                put(&mut fields, &columns, "Album", item.album.clone());
            }
            let airs = [item.airs_before_season, item.airs_after_season, item.airs_before_episode, item.index_number_end];
            if columns.contains("Data")
                && airs.iter().any(Option::is_some)
                && let Some(data) = with_airs(table("BaseItems").filter(col("Id").eq(items[&item.id].as_str())).value("Data").await?, airs)
            {
                fields = fields.set("Data", data);
            }
            table("BaseItems").filter(col("Id").eq(items[&item.id].as_str())).update(fields).await?;
        }
        if has_providers {
            table("BaseItemProviders").filter(col("ItemId").is_in(texts.clone())).delete().await?;
            let mut rows = Vec::new();
            for item in &ours {
                for (provider, value) in item.provider_ids.iter().flat_map(|p| p.value().iter()) {
                    rows.push(values! { ItemId: items[&item.id].as_str(), ProviderId: provider.as_str(), ProviderValue: value.as_str() });
                }
            }
            insert("BaseItemProviders", rows).await?;
        }
        if has_values {
            let links: Vec<(String, String)> = table("ItemValuesMap").select(["ItemId", "ItemValueId"]).filter(col("ItemId").is_in(texts.clone())).get().await?;
            let old: Vec<String> = links.into_iter().map(|(_, value)| value).filter(|value| typed.contains(value)).collect();
            if !old.is_empty() {
                table("ItemValuesMap").filter(col("ItemId").is_in(texts.clone()) & col("ItemValueId").is_in(old)).delete().await?;
            }
            let (mut created, mut links) = (Vec::new(), HashSet::new());
            for item in &ours {
                let text = items[&item.id].clone();
                let named: Vec<(i64, String)> = item.genres.try_loaded().into_iter().flatten().map(|g| (2, g.name.clone()))
                    .chain(item.studios.iter().flat_map(|s| s.value().iter().map(|n| (3, n.clone()))))
                    .chain(item.tags.iter().flat_map(|t| t.value().iter().map(|n| (4, n.clone())))).collect();
                for (kind, name) in named {
                    let id = match by_name.get(&(kind, name.clone())) {
                        Some(id) => id.clone(),
                        None => {
                            let id = uuid().hyphenated().to_string().to_uppercase();
                            let row = values! { ItemValueId: id.as_str(), Type: kind, Value: name.as_str() };
                            created.push(if clean { row.set("CleanValue", Item::search_key(&name)) } else { row });
                            by_name.insert((kind, name), id.clone());
                            id
                        }
                    };
                    links.insert((text.clone(), id));
                }
            }
            insert("ItemValues", created).await?;
            insert("ItemValuesMap", links.into_iter().map(|(item, value)| values! { ItemId: item.as_str(), ItemValueId: value.as_str() }).collect()).await?;
        }
        count += ours.len() as u64;
    }
    Ok(count)
}

/// Sets `name` when Jellyfin has that column.
/// An episode's `Data` JSON with where it airs and its last episode, other keys kept; Jellyfin reads these from there alone.
/// `None` when the stored JSON cannot be read: it is left as is rather than replaced.
fn with_airs(data: Option<String>, airs: [Option<i32>; 4]) -> Option<String> {
    let mut json: serde_json::Map<String, serde_json::Value> = match data.filter(|d| !d.trim().is_empty()) {
        Some(data) => serde_json::from_str(&data).ok()?,
        None => Default::default(),
    };
    for (key, value) in crate::jellyfin::import::AIRS.iter().zip(airs) {
        json.insert((*key).to_owned(), value.into());
    }
    Some(serde_json::Value::Object(json).to_string())
}

fn put(fields: &mut Values, columns: &HashSet<&str>, name: &str, value: impl IntoExpr) {
    if columns.contains(name) {
        *fields = std::mem::take(fields).set(name, value);
    }
}

/// `a|b|c`, `None` when empty: the import's `list` reads it back.
fn joined(names: &[String]) -> Option<String> {
    (!names.is_empty()).then(|| names.join("|"))
}

/// A date as Jellyfin stores it: midnight, with the same fraction the import ignores.
fn stamp(date: Option<Date>) -> Option<String> {
    date.map(|d| format!("{d} 00:00:00.0000000"))
}

async fn insert(table: &str, rows: Vec<Values>) -> laravel::Result<()> {
    for batch in rows.chunks(500) {
        db::table(table).connection("jellyfin").insert(batch.to_vec()).await?;
    }
    Ok(())
}
