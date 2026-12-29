use laravel::db;
use laravel::model::{HasMany, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::Item;

#[model]
pub struct Library {
    pub id: Uuid,
    pub name: String,
    pub kind: String,
    pub paths: db::Json<Vec<String>>,
    pub options: Option<serde_json::Value>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    #[serde(skip)]
    pub items: HasMany<Item>,
}

impl Library {
    /// Deletes the library and its items: the foreign key alone would only null their `library_id`.
    pub async fn remove(&self) -> laravel::Result<()> {
        let ids = Item::query().filter(Item::library_id.eq(self.id)).pluck(Item::id).await?;
        Item::destroy(ids).await?;
        Library::query().filter(Library::id.eq(self.id)).delete().await?;
        Ok(())
    }
}
