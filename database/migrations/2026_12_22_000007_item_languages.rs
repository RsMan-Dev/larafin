use std::collections::{BTreeSet, HashMap};

use laravel::db::{Driver, FromRow, Transaction};
use laravel::str::Uuid;

use crate::models::{Node, Stored, all_languages, stored_list};

#[derive(FromRow)]
struct Row {
    id: Uuid,
    parent_id: Option<Uuid>,
    series_id: Option<Uuid>,
    primary_version_id: Option<Uuid>,
    media: Option<Stored>,
}

/// Each item's audio and subtitle languages, filled once from the media documents: the hooks keep them from then on.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema().alter("items", |table| {
        table.json("audio_languages").nullable();
        table.json("subtitle_languages").nullable();
        table.json("contained_audio_languages").nullable();
        table.json("contained_subtitle_languages").nullable();
    }).await?;
    let rows = tx.query("SELECT i.id, i.parent_id, i.series_id, i.primary_version_id, d.data AS media FROM items i LEFT JOIN documents d ON d.id = i.media_id").select().await?;
    let rows = rows.iter().map(Row::from_row).collect::<laravel::Result<Vec<_>>>()?;
    let nodes: HashMap<Uuid, Node> = rows.iter().map(|r| (r.id, Node { parent: r.parent_id, series: r.series_id, primary: r.primary_version_id, media: r.media.as_ref().map(|v| &**v) })).collect();
    let update = if tx.driver() == Driver::Postgres {
        "UPDATE items SET audio_languages = $1::jsonb, subtitle_languages = $2::jsonb, contained_audio_languages = $3::jsonb, contained_subtitle_languages = $4::jsonb WHERE id = $5"
    } else {
        "UPDATE items SET audio_languages = ?, subtitle_languages = ?, contained_audio_languages = ?, contained_subtitle_languages = ? WHERE id = ?"
    };
    let list = |codes: &BTreeSet<String>| stored_list(codes).map(|list| serde_json::to_string(&list)).transpose();
    for (id, value) in all_languages(&nodes) {
        tx.query(update).bind(list(&value.own.audio)?).bind(list(&value.own.subtitle)?).bind(list(&value.contained.audio)?).bind(list(&value.contained.subtitle)?).bind(id).statement().await?;
    }
    Ok(())
}
