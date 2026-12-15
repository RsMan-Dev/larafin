//! The items of larafin's API as the extension reads them.

use std::collections::HashMap;

use larafin_sdk::{Request, host};
use serde::Deserialize;

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Item {
    #[serde(rename = "Type")]
    pub kind: String,
    pub provider_ids: HashMap<String, String>,
    pub run_time_ticks: u64,
    pub parent_index_number: Option<u32>,
    pub index_number: Option<u32>,
    pub series_id: Option<String>,
}

pub fn item(id: &str) -> Result<Item, String> {
    host::api(&Request::get(&format!("/Items/{id}")))?.parse()
}
