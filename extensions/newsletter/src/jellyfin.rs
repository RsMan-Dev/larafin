//! The library's additions, read from larafin's own API.

use larafin_sdk::{Request, host};
use serde::Deserialize;

use crate::plan::{self, Entry};

/// Items are listed this many at a time.
const PAGE: usize = 200;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Page {
    items: Vec<Entry>,
}

/// The items of the given types added after `since` (unix seconds), newest first.
pub fn added(types: &[&str], since: u64) -> Result<Vec<Entry>, String> {
    let mut out = Vec::new();
    if types.is_empty() {
        return Ok(out);
    }
    let types = types.join(",");
    let mut start = 0;
    loop {
        let path = format!(
            "/Items?Recursive=true&IncludeItemTypes={types}&SortBy=DateCreated&SortOrder=Descending&Fields=ProductionYear,DateCreated&StartIndex={start}&Limit={PAGE}"
        );
        let page: Page = host::api(&Request::get(&path))?.parse()?;
        let count = page.items.len();
        for entry in page.items {
            match entry.date_created.as_deref().and_then(plan::unix) {
                Some(created) if created > since => out.push(entry),
                // Sorted newest first: the rest is older too.
                Some(_) => return Ok(out),
                None => {}
            }
        }
        if count < PAGE {
            return Ok(out);
        }
        start += count;
    }
}
