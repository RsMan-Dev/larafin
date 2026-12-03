use std::collections::BTreeMap;

use laravel::db;
use laravel::model::model;
use laravel::str::Uuid;

use crate::models::Image;

#[model(table = "people", searchable)]
pub struct Person {
    pub id: Uuid,
    #[search]
    pub name: String,
    #[serde(skip)]
    pub images: Option<db::Json<Vec<Image>>>,
    pub provider_ids: Option<db::Json<BTreeMap<String, String>>>,
}

impl laravel::search::Searchable for Person {}
