//! larafin's libraries and items as the merge reads them, and the calls that merge and split them.

use std::collections::{BTreeMap, BTreeSet};

use larafin_sdk::{LogLevel, Request, Response, host};
use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::Settings;
use crate::plan::{self, Group, Item};

/// Items are listed this many at a time.
const PAGE: u64 = 200;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Library {
    name: String,
    item_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Page<T> {
    items: Vec<T>,
    total_record_count: u64,
}

fn call(request: &Request) -> Result<Response, String> {
    let answer = host::api(request)?;
    if (200..300).contains(&answer.status) {
        Ok(answer)
    } else {
        Err(format!("larafin answered {} to {}", answer.status, request.path))
    }
}

pub fn get<T: DeserializeOwned>(path: &str) -> Result<T, String> {
    call(&Request::get(path))?.parse()
}

fn send(method: &str, path: &str) -> Result<(), String> {
    let mut request = Request::get(path);
    request.method = method.into();
    call(&request).map(|_| ())
}

fn libraries(s: &Settings) -> Result<Vec<Library>, String> {
    Ok(get::<Vec<Library>>("/Library/VirtualFolders")?.into_iter().filter(|l| plan::chosen(&l.item_id, &s.libraries)).collect())
}

/// The items of one kind in one library, each tagged with the library's name.
fn listing(library: &Library, kinds: &str) -> Result<Vec<Item>, String> {
    let mut out = Vec::new();
    let mut start = 0;
    loop {
        let path = format!(
            "/Items?ParentId={}&Recursive=true&IncludeItemTypes={kinds}&Fields=ProviderIds,Path,MediaSourceCount&StartIndex={start}&Limit={PAGE}",
            library.item_id
        );
        let page: Page<Item> = get(&path)?;
        let count = page.items.len() as u64;
        out.extend(page.items.into_iter().map(|item| Item { library: library.name.clone(), ..item }));
        start += count;
        if count == 0 || start >= page.total_record_count {
            return Ok(out);
        }
    }
}

/// The listed movies (and episodes, when asked) of the chosen libraries, with the provider ids of their series.
pub fn listed(s: &Settings, episodes: bool) -> Result<(Vec<Item>, BTreeMap<String, String>), String> {
    let kinds = if episodes { "Movie,Episode" } else { "Movie" };
    let mut items = Vec::new();
    let mut series = BTreeMap::new();
    for library in libraries(s)? {
        items.extend(listing(&library, kinds)?);
        if episodes {
            for show in listing(&library, "Series")? {
                if let Some(key) = plan::provider(&show.provider_ids) {
                    series.insert(show.id, key);
                }
            }
        }
    }
    Ok((items, series))
}

pub fn groups(s: &Settings) -> Result<Vec<Group>, String> {
    let (items, series) = listed(s, s.episodes)?;
    Ok(plan::groups(items, &series))
}

/// Merges the group's batch and marks its ids as merged by this extension, so that a split undoes only those.
pub fn merge(group: &Group) -> Result<(), String> {
    let ids = plan::batch(group);
    send("POST", &format!("/Videos/MergeVersions?Ids={}", ids.join(",")))?;
    for id in ids {
        host::set(&format!("merged:{id}"), b"1");
    }
    Ok(())
}

/// Separates the listed items this extension merged and that still have several versions; a failing one is logged and the others still go.
pub fn split_all(s: &Settings) -> Result<usize, String> {
    let (items, _) = listed(s, true)?;
    let marked: BTreeSet<String> = items.iter().filter(|i| host::get(&format!("merged:{}", i.id)).is_some()).map(|i| i.id.clone()).collect();
    let mut done = 0;
    for id in plan::to_split(&items, &marked) {
        match send("DELETE", &format!("/Videos/{id}/AlternateSources")) {
            Ok(()) => {
                done += 1;
                host::delete(&format!("merged:{id}"));
            }
            Err(e) => host::log(LogLevel::Warn, &format!("merge-versions: split {id}: {e}")),
        }
    }
    Ok(done)
}
