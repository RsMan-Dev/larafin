use std::collections::BTreeMap;

use laravel::db;
use laravel::model::{Changes, Draft, Hooks, model};
use laravel::str::Uuid;

use crate::models::Image;

#[larafin_macros::extend_serialize]
#[model(table = "people", searchable, hooks)]
#[serde(rename_all = "PascalCase")]
pub struct Person {
    #[serde(serialize_with = "crate::jellyfin::resources::id")]
    pub id: Uuid,
    #[search]
    pub name: String,
    /// Jellyfin's SQL `lower()` of the name (ASCII only), the /Persons order.
    #[serde(skip)]
    pub sort_name: String,
    /// The name a search matches: lowercase, no diacritics.
    #[serde(skip)]
    pub search_name: String,
    #[serde(skip)]
    pub images: Option<db::Json<Vec<Image>>>,
    #[serde(skip_serializing)]
    pub provider_ids: Option<db::Json<BTreeMap<String, String>>>,
}

impl laravel::search::Searchable for Person {}

impl Hooks for Person {
    async fn creating(person: &mut Draft<Self>) -> laravel::Result<()> {
        if let Some(key) = person.get(Person::name).map(|name| name.to_ascii_lowercase()) {
            person.set(Person::sort_name, key);
        }
        if let Some(key) = person.get(Person::name).map(|name| crate::models::Item::search_key(&name)) {
            person.set(Person::search_name, key);
        }
        Ok(())
    }

    async fn updating(&mut self, changes: &Changes<Self>) -> laravel::Result<()> {
        if changes.has(Person::name) {
            self.sort_name = self.name.to_ascii_lowercase();
            self.search_name = crate::models::Item::search_key(&self.name);
        }
        Ok(())
    }
}
