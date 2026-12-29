//! A section read as a type and kept until that section is saved: sort rules are asked for with every item.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::read::saved;

type Slot = (String, TypeId);
// A static: `typed` is read by `sort_rules`, a synchronous trait method, which cannot resolve a service.
static TYPED: LazyLock<Mutex<HashMap<Slot, Arc<dyn Any + Send + Sync>>>> = LazyLock::new(Default::default);

/// The saved section read as `T`, its default when it does not read as `T`, kept until the section is saved.
pub fn typed<T: DeserializeOwned + Default + Send + Sync + 'static>(key: &str) -> Arc<T> {
    cached(key, || saved(key))
}

/// Forgets every type read from the section, as its file changed.
pub(crate) fn forget(key: &str) {
    TYPED.lock().unwrap_or_else(PoisonError::into_inner).retain(|(known, _), _| known != key);
}

fn cached<T: DeserializeOwned + Default + Send + Sync + 'static>(key: &str, read: impl FnOnce() -> Arc<Value>) -> Arc<T> {
    let slot = (key.to_owned(), TypeId::of::<T>());
    if let Some(found) = TYPED.lock().unwrap_or_else(PoisonError::into_inner).get(&slot).and_then(|v| v.clone().downcast::<T>().ok()) {
        return found;
    }
    let value: Arc<T> = Arc::new(serde_json::from_value(read().as_ref().clone()).unwrap_or_default());
    TYPED.lock().unwrap_or_else(PoisonError::into_inner).insert(slot, value.clone());
    value
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use serde::Deserialize;
    use serde_json::json;

    use super::*;

    #[derive(Deserialize, Default, Debug, PartialEq)]
    #[serde(rename_all = "PascalCase", default)]
    struct Words {
        sort_remove_words: Vec<String>,
    }

    #[test]
    fn a_section_reads_as_its_type() {
        let words: Arc<Words> = cached("typed-read", || Arc::new(json!({ "SortRemoveWords": ["the"] })));
        assert_eq!(words.sort_remove_words, vec!["the"]);
    }

    #[test]
    fn a_section_that_does_not_read_as_its_type_gives_the_default() {
        let words: Arc<Words> = cached("typed-default", || Arc::new(json!({ "SortRemoveWords": 3 })));
        assert_eq!(*words, Words::default());
    }

    #[test]
    fn an_unsaved_section_gives_the_default() {
        let words: Arc<Words> = cached("typed-unsaved", || Arc::new(Value::Null));
        assert!(words.sort_remove_words.is_empty());
    }

    #[test]
    fn a_read_is_kept_until_the_section_is_forgotten() {
        let reads = Cell::new(0);
        let read = || {
            reads.set(reads.get() + 1);
            Arc::new(json!({ "SortRemoveWords": ["an"] }))
        };
        let first: Arc<Words> = cached("typed-kept", read);
        let second: Arc<Words> = cached("typed-kept", || Arc::new(Value::Null));
        assert!(Arc::ptr_eq(&first, &second));
        forget("typed-kept");
        let third: Arc<Words> = cached("typed-kept", read);
        assert_eq!(reads.get(), 2);
        assert_eq!(third.sort_remove_words, vec!["an"]);
    }

    #[test]
    fn forgetting_one_section_keeps_the_others() {
        let kept: Arc<Words> = cached("typed-other", || Arc::new(json!({ "SortRemoveWords": ["a"] })));
        forget("typed-forgotten");
        let again: Arc<Words> = cached("typed-other", || Arc::new(Value::Null));
        assert!(Arc::ptr_eq(&kept, &again));
    }
}
