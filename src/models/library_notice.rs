use laravel::db;
use laravel::model::model;
use laravel::str::Uuid;
use laravel::time::Timestamp;

/// The items one scan added, updated and removed, kept until the server relays them.
#[model]
pub struct LibraryNotice {
    pub id: i64,
    pub library_id: Uuid,
    pub added: db::Json<Vec<Uuid>>,
    pub updated: db::Json<Vec<Uuid>>,
    pub removed: db::Json<Vec<Uuid>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
