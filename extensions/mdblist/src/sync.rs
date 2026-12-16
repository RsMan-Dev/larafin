//! Brings each list's collection in line with the library: additions and removals only.

use std::collections::BTreeSet;

use larafin_sdk::{LogLevel, encode, host, settings};
use serde::Deserialize;

use crate::api::{self, Entry};
use crate::library::{self, Item};
use crate::matching::Index;
use crate::source::Source;
use crate::store::{self, List};

/// Items per request, so a long change does not overflow the URL.
const CHUNK: usize = 100;

#[derive(Deserialize, Default)]
#[serde(default)]
struct Settings {
    api_key: String,
}

/// What a collection holding `held` must gain and lose to hold `wanted`.
pub fn diff(held: &BTreeSet<String>, wanted: &BTreeSet<String>) -> (Vec<String>, Vec<String>) {
    (wanted.difference(held).cloned().collect(), held.difference(wanted).cloned().collect())
}

/// Reads the list before any write, so a failed read changes nothing. A collection an administrator deleted is made again.
fn one(key: &str, list: &List, library: &[Item]) -> Result<(), String> {
    let source = Source::parse(&list.source).ok_or("the list's source is not a MDBList list")?;
    let entries: Vec<Entry> = api::fetch_all(key, &source)?;
    let index = Index::new(&entries);
    let wanted: BTreeSet<String> = library.iter().filter(|i| index.holds(i.kind, &i.ids)).map(|i| i.id.clone()).collect();
    let kept = match &list.collection_id {
        Some(id) => library::collection(id)?.map(|item| (id.clone(), item)),
        None => None,
    };
    let (collection, held) = match kept {
        Some((id, item)) => {
            library::rename(&id, &item, &list.name)?;
            let held = library::members(&id)?;
            (id, held)
        }
        None => {
            let id = library::create(&list.name)?;
            store::set_collection(&list.id, &id);
            (id, BTreeSet::new())
        }
    };
    let (adds, removes) = diff(&held, &wanted);
    for chunk in adds.chunks(CHUNK) {
        library::add(&collection, chunk)?;
    }
    for chunk in removes.chunks(CHUNK) {
        library::remove(&collection, chunk)?;
    }
    Ok(())
}

/// Syncs every list, keeping each one's error for the page; the library is read once for all of them.
pub fn all() -> Result<(), String> {
    let key = settings::<Settings>()?.api_key.trim().to_string();
    if key.is_empty() {
        return Err("no MDBList API key in the settings".into());
    }
    let library = library::library()?;
    for list in store::all() {
        let result = one(&key, &list, &library).map_err(|e| e.replace(&encode(&key), "***").replace(key.as_str(), "***"));
        if let Err(e) = &result {
            host::log(LogLevel::Warn, &format!("mdblist {}: {e}", list.id));
        }
        store::set_error(&list.id, result.err().as_deref());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn diff_adds_and_removes_only_the_changes() {
        let (adds, removes) = diff(&set(&["a", "b"]), &set(&["b", "c"]));
        assert_eq!(adds, vec!["c"]);
        assert_eq!(removes, vec!["a"]);
    }

    #[test]
    fn a_synced_collection_needs_nothing_again() {
        let (adds, removes) = diff(&set(&["a", "b"]), &set(&["a", "b"]));
        assert!(adds.is_empty() && removes.is_empty());
        let (adds, removes) = diff(&set(&[]), &set(&[]));
        assert!(adds.is_empty() && removes.is_empty());
    }
}
