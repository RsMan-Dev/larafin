//! The items of larafin's API as the extension reads them, and the played marks it sets.

use std::collections::HashMap;

use larafin_sdk::{Request, host};
use serde::Deserialize;

const PAGE: usize = 200;

#[derive(Deserialize, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct Item {
    pub id: String,
    #[serde(rename = "Type")]
    pub kind: String,
    pub provider_ids: HashMap<String, String>,
    pub run_time_ticks: u64,
    pub parent_index_number: Option<u32>,
    pub index_number: Option<u32>,
    pub series_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Page {
    items: Vec<Item>,
}

pub fn item(id: &str) -> Result<Item, String> {
    host::api(&Request::get(&format!("/Items/{id}")))?.parse()
}

/// Every item of `query` in the user's view, page by page.
pub fn list(user: &str, query: &str) -> Result<Vec<Item>, String> {
    let mut all = Vec::new();
    loop {
        let path = format!("/Users/{user}/Items?{query}&Recursive=true&SortBy=SortName&Fields=ProviderIds,ParentIndexNumber,IndexNumber,SeriesId&StartIndex={}&Limit={PAGE}", all.len());
        let page: Page = host::api(&Request::get(&path))?.parse()?;
        let full = page.items.len() == PAGE;
        all.extend(page.items);
        if !full {
            return Ok(all);
        }
    }
}

pub fn mark_played(user: &str, item: &str) -> Result<(), String> {
    let mut request = Request::get(&format!("/Users/{user}/PlayedItems/{item}"));
    request.method = "POST".into();
    let answer = host::api(&request)?;
    if (200..300).contains(&answer.status) { Ok(()) } else { Err(format!("HTTP {}", answer.status)) }
}
