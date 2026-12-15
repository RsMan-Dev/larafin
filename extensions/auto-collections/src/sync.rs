//! Brings each rule's collection in line with the library, by additions and removals only.

use std::collections::BTreeSet;

use larafin_sdk::{LogLevel, host};
use serde::{Deserialize, Serialize};

use crate::library::{self, Item};
use crate::rules::Rule;
use crate::store;

/// Items per request, so a long change does not overflow the URL.
const CHUNK: usize = 100;
/// Names a preview shows.
const SHOWN: usize = 20;

#[derive(Serialize, Deserialize)]
pub struct Preview {
    pub count: usize,
    pub names: Vec<String>,
}

/// What a collection holding `held` must gain and lose to hold `wanted`.
pub fn diff(held: &BTreeSet<String>, wanted: &BTreeSet<String>) -> (Vec<String>, Vec<String>) {
    (wanted.difference(held).cloned().collect(), held.difference(wanted).cloned().collect())
}

fn matching<'a>(rule: &Rule, items: &'a [Item]) -> Result<Vec<&'a Item>, String> {
    let matcher = rule.matcher()?;
    let mut found = Vec::new();
    for item in items {
        if matcher.matches(item)? {
            found.push(item);
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(found)
}

pub fn preview(rule: &Rule) -> Result<Preview, String> {
    let items = library::library()?;
    let found = matching(rule, &items)?;
    Ok(Preview { count: found.len(), names: found.iter().take(SHOWN).map(|i| i.name.clone()).collect() })
}

/// Syncs one rule against the library and the collection's real contents. A collection an administrator
/// deleted is made again; an item the administrator added by hand is removed unless the rule matches it.
fn one(rule: &Rule, items: &[Item]) -> Result<(), String> {
    let wanted: BTreeSet<String> = matching(rule, items)?.iter().map(|i| i.id.clone()).collect();
    let live = match store::collection(&rule.id) {
        Some(id) => library::exists(&id)?.then_some(id),
        None => None,
    };
    let (collection, held) = match live {
        Some(id) => {
            let held = library::members(&id)?;
            (id, held)
        }
        None if wanted.is_empty() => return Ok(()),
        None => {
            let id = library::create(&rule.name)?;
            store::set_collection(&rule.id, &id);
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

/// Syncs every rule, logging the ones that fail; the library is read once for all of them.
pub fn all() -> Result<(), String> {
    let items = library::library()?;
    for rule in store::all() {
        if let Err(e) = one(&rule, &items) {
            host::log(LogLevel::Warn, &format!("auto-collections {}: {e}", rule.id));
        }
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
        let wanted = set(&["a", "b"]);
        let (adds, removes) = diff(&wanted, &wanted);
        assert!(adds.is_empty() && removes.is_empty());
        let (adds, removes) = diff(&set(&[]), &set(&[]));
        assert!(adds.is_empty() && removes.is_empty());
    }
}
