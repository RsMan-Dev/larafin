use laravel::model::{create, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

/// One line of the dashboard's activity log.
#[model]
pub struct Activity {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub user_id: Option<Uuid>,
    pub item_id: Option<Uuid>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl Activity {
    pub async fn log(kind: &str, name: String, user_id: Option<Uuid>, item_id: Option<Uuid>) -> laravel::Result<()> {
        create!(Activity { kind: kind, name: name, user_id: user_id, item_id: item_id }).await?;
        Ok(())
    }
}
