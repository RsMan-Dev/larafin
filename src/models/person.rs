use laravel::model::model;
use laravel::str::Uuid;

#[model(table = "people")]
#[serde(rename_all = "PascalCase")]
pub struct Person {
    pub id: Uuid,
    pub name: String,
    #[serde(skip)]
    pub images: Option<serde_json::Value>,
    pub provider_ids: Option<serde_json::Value>,
}
