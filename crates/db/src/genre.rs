use laravel::model::model;
use laravel::str::Uuid;

#[model(searchable)]
pub struct Genre {
    pub id: Uuid,
    #[search]
    pub name: String,
}

impl laravel::search::Searchable for Genre {}
