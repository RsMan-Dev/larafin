use laravel::db::{Transaction, Driver};

/// Device names and clients were stored as the header sent them, URL-encoded; Jellyfin keeps them decoded.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    let update = if tx.driver() == Driver::Postgres {
        "UPDATE devices SET device_name = $1, app_name = $2, app_version = $3 WHERE id = $4"
    } else {
        "UPDATE devices SET device_name = ?, app_name = ?, app_version = ? WHERE id = ?"
    };
    let rows = tx.query("SELECT id, device_name, app_name, app_version FROM devices").select().await?;
    for row in rows {
        let fields: Vec<String> = ["device_name", "app_name", "app_version"].iter().map(|c| row.try_get(*c)).collect::<Result<_, _>>()?;
        let decoded: Vec<String> = fields.iter().map(|f| percent_encoding::percent_decode_str(&f.replace('+', " ")).decode_utf8_lossy().into_owned()).collect();
        if decoded != fields {
            let id: i64 = row.try_get("id")?;
            tx.query(update).bind(decoded[0].clone()).bind(decoded[1].clone()).bind(decoded[2].clone()).bind(id).statement().await?;
        }
    }
    Ok(())
}
