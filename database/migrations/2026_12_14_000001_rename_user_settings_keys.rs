use laravel::db::{AnyTransaction, Driver};
use laravel::str::Uuid;
use serde_json::Value;

use crate::models::User;

/// Renames each user's `policy` and `configuration` keys to the names the types serialize now.
pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    let update = if tx.driver() == Driver::Postgres { "UPDATE users SET policy = $1, configuration = $2 WHERE id = $3" } else { "UPDATE users SET policy = ?, configuration = ? WHERE id = ?" };
    for row in tx.query("SELECT id, policy, configuration FROM users").select().await? {
        let (id, mut policy, mut configuration): (Uuid, Option<Value>, Option<Value>) = (row.try_get("id")?, row.try_get("policy")?, row.try_get("configuration")?);
        for document in [&mut policy, &mut configuration].into_iter().flatten().filter_map(Value::as_object_mut) {
            User::rename_keys(document);
        }
        tx.query(update).bind(policy).bind(configuration).bind(id).statement().await?;
    }
    Ok(())
}
