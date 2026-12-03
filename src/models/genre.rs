use laravel::model::model;
use laravel::str::Uuid;

#[model]
pub struct Genre {
    pub id: Uuid,
    pub name: String,
}
