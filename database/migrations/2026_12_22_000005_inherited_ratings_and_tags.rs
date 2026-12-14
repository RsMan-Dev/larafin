use std::collections::HashMap;

use laravel::db::{Driver, FromRow, Transaction};
use laravel::str::Uuid;

use crate::models::{Link, inherit_all};

#[derive(FromRow)]
struct Row {
    id: Uuid,
    parent_id: Option<Uuid>,
    series_id: Option<Uuid>,
    official_rating: Option<String>,
    clean_tags: Option<String>,
}

/// Each item's inherited rating and tags, filled once from its parents and series: the hooks keep them from then on.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.integer("inherited_rating_value").nullable();
        table.integer("inherited_rating_sub_value").nullable();
        table.json("inherited_tags").nullable();
    }).await?;
    let select = if tx.driver() == Driver::Postgres {
        "SELECT id, parent_id, series_id, official_rating, clean_tags::text AS clean_tags FROM items"
    } else {
        "SELECT id, parent_id, series_id, official_rating, clean_tags FROM items"
    };
    let rows = tx.query(select).select().await?;
    let rows = rows.iter().map(Row::from_row).collect::<laravel::Result<Vec<_>>>()?;
    let links: HashMap<Uuid, Link> = rows.iter().map(|row| {
        let tags = row.clean_tags.as_deref().and_then(|text| serde_json::from_str(text).ok()).unwrap_or_default();
        (row.id, Link { parent: row.parent_id, series: row.series_id, rating: row.official_rating.clone(), tags })
    }).collect();
    // Read from the file, not through the `local` disk: resolving a disk during a test's slot rebuild blocks storage fakes.
    let country = crate::jellyfin::access::saved("system")["MetadataCountryCode"].as_str().unwrap_or("US").to_lowercase();
    let values = inherit_all(&links, &country);
    let update = if tx.driver() == Driver::Postgres {
        "UPDATE items SET inherited_rating_value = $1, inherited_rating_sub_value = $2, inherited_tags = $3::jsonb WHERE id = $4"
    } else {
        "UPDATE items SET inherited_rating_value = ?, inherited_rating_sub_value = ?, inherited_tags = ? WHERE id = ?"
    };
    for row in rows {
        let own = values.get(&row.id).cloned().unwrap_or_default();
        tx.query(update).bind(own.rating.map(|r| r.0)).bind(own.rating.map(|r| r.1)).bind(serde_json::to_string(&own.tags)?).bind(row.id).statement().await?;
    }
    Ok(())
}
