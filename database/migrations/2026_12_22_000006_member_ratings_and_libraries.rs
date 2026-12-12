use std::collections::HashMap;

use laravel::db::{Driver, FromRow, Transaction};
use laravel::str::Uuid;

use crate::models::member_values;

#[derive(FromRow)]
struct Row {
    id: Uuid,
    kind: String,
    library_id: Option<Uuid>,
    inherited_rating_value: Option<i32>,
    inherited_rating_sub_value: Option<i32>,
}

#[derive(FromRow)]
struct Pair {
    container: Uuid,
    item: Uuid,
}

/// Each BoxSet's and playlist's members' rating and libraries, filled once from the items and their memberships: the writes keep them from then on.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.integer("members_rating_value").nullable();
        table.integer("members_rating_sub_value").nullable();
        table.json("member_library_ids").nullable();
    }).await?;
    let rows = tx.query("SELECT id, kind, library_id, inherited_rating_value, inherited_rating_sub_value FROM items").select().await?;
    let items: HashMap<Uuid, Row> = rows.iter().map(Row::from_row).collect::<laravel::Result<Vec<_>>>()?.into_iter().map(|row| (row.id, row)).collect();
    let pairs = tx.query("SELECT collection_id AS container, item_id AS item FROM collection_item UNION ALL SELECT playlist_id AS container, item_id AS item FROM playlist_entries").select().await?;
    let pairs = pairs.iter().map(Pair::from_row).collect::<laravel::Result<Vec<_>>>()?;
    let mut members: HashMap<Uuid, Vec<Uuid>> = HashMap::new();
    for pair in pairs {
        members.entry(pair.container).or_default().push(pair.item);
    }
    let update = if tx.driver() == Driver::Postgres {
        "UPDATE items SET members_rating_value = $1, members_rating_sub_value = $2, member_library_ids = $3::jsonb WHERE id = $4"
    } else {
        "UPDATE items SET members_rating_value = ?, members_rating_sub_value = ?, member_library_ids = ? WHERE id = ?"
    };
    for (container, ids) in members {
        let Some(set) = items.get(&container) else { continue };
        let values: Vec<_> = ids.iter().filter_map(|id| items.get(id)).map(|m| (m.inherited_rating_value, m.inherited_rating_sub_value, m.library_id)).collect();
        let (rating, libraries) = member_values(&values);
        let libraries = if set.kind == "BoxSet" { libraries } else { None };
        tx.query(update).bind(rating.map(|r| r.0)).bind(rating.map(|r| r.1)).bind(libraries.map(|ids| serde_json::to_string(&ids)).transpose()?).bind(container).statement().await?;
    }
    Ok(())
}
