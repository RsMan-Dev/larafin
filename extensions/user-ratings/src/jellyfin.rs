//! The item of larafin's API that the ratings read: as the signed-in user.

use larafin_sdk::{Request, host};
use serde::Deserialize;

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Item {
    #[serde(rename = "Type")]
    pub kind: String,
}

pub fn item(id: &str) -> Result<Item, String> {
    host::api(&Request::get(&format!("/Items/{id}")))?.parse()
}
