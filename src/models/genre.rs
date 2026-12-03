use laravel::model::model;
use laravel::str::Uuid;

#[model]
#[serde(rename_all = "PascalCase")]
pub struct Genre {
    pub id: Uuid,
    pub name: String,
}
