use std::collections::BTreeMap;

use laravel::db;
use laravel::model::{Changes, Draft, Hooks, Model, model};
use laravel::search::__Declared;
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::models::Image;
use crate::models::search_document::PersonDocument;

#[larafin_macros::extend_serialize]
#[model(table = "people", searchable(document = PersonDocument), hooks)]
#[serde(rename_all = "PascalCase")]
pub struct Person {
    #[serde(skip_serializing)]
    pub id: Uuid,
    #[serde(skip_serializing)]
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
    /// The TMDB biography, shown on the person's detail (Jellyfin's Overview).
    #[serde(rename = "Overview", skip_serializing_if = "Option::is_none")]
    pub overview: Option<String>,
    #[serde(skip)]
    pub date_last_refreshed: Option<Timestamp>,
}

impl laravel::search::Searchable for Person {
    fn needs_reindex(&self, changes: &Changes<Self>) -> bool {
        changes.columns().any(|column| column == Self::META.key.name() || Self::__FIELDS.iter().any(|field| field.name == column))
    }
}

impl Hooks for Person {
    async fn creating(person: &mut Draft<Self>) -> laravel::Result<()> {
        if let Some(key) = person.get(Person::name).map(|name| name.to_ascii_lowercase()) {
            person.set(Person::sort_name, key);
        }
        if let Some(key) = person.get(Person::name).map(|name| crate::models::Item::search_key(name)) {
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
