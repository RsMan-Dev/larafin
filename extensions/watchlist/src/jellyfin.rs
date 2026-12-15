//! The items of larafin's API as the watchlist reads them: as the signed-in user, or as an administrator in events.

use larafin_sdk::{Request, host};
use serde::Deserialize;

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Item {
    #[serde(rename = "Type")]
    pub kind: String,
    pub run_time_ticks: u64,
}

pub fn item(id: &str) -> Result<Item, String> {
    host::api(&Request::get(&format!("/Items/{id}")))?.parse()
}
