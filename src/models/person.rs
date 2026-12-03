use std::collections::BTreeMap;

use laravel::db;
use laravel::model::model;
use laravel::str::Uuid;

use crate::models::Image;

#[model(table = "people")]
pub struct Person {
    pub id: Uuid,
    pub name: String,
    #[serde(skip)]
    pub images: Option<db::Json<Vec<Image>>>,
    pub provider_ids: Option<db::Json<BTreeMap<String, String>>>,
}
