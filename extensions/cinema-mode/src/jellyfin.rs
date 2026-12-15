//! The items of larafin's API the intros read, as the user who plays (`host::api` answers as an administrator here).

use larafin_sdk::{Request, host};
use serde::{Deserialize, de::DeserializeOwned};

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Item {
    pub id: String,
    #[serde(rename = "Type")]
    pub kind: String,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
struct Listing {
    items: Vec<Item>,
}

fn get<T: DeserializeOwned>(path: &str) -> Result<T, String> {
    host::api(&Request::get(path))?.parse()
}

pub fn item(user: &str, id: &str) -> Result<Item, String> {
    get(&format!("/Users/{user}/Items/{id}"))
}

pub fn trailers(user: &str, id: &str) -> Result<Vec<Item>, String> {
    get(&format!("/Users/{user}/Items/{id}/LocalTrailers"))
}

pub fn list(path: &str) -> Result<Vec<Item>, String> {
    get::<Listing>(path).map(|listing| listing.items)
}

pub fn is_admin(user: &str) -> Result<bool, String> {
    let account: serde_json::Value = get(&format!("/Users/{user}"))?;
    Ok(account["Policy"]["IsAdministrator"].as_bool() == Some(true))
}
