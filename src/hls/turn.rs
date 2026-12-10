//! One run per key: a later caller waits for the running one, then finds what it left in the cache.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::OwnedMutexGuard;

pub(super) type Turns = Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>;

/// Held while the run of `key` goes on; its entry leaves the map when no one else waits, whatever way the run ends.
pub(super) struct Turn {
    turns: &'static Turns,
    key: String,
    _held: OwnedMutexGuard<()>,
}

pub(super) async fn turn(turns: &'static Turns, key: String) -> Turn {
    let lock = turns.lock().unwrap().entry(key.clone()).or_default().clone();
    Turn {
        turns,
        key,
        _held: lock.lock_owned().await,
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut turns = self.turns.lock().unwrap();
        // The map and this guard hold the two references left when nobody waits.
        if turns.get(&self.key).is_some_and(|l| Arc::strong_count(l) <= 2) {
            turns.remove(&self.key);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    static TURNS: LazyLock<super::Turns> = LazyLock::new(Default::default);

    #[tokio::test]
    async fn the_entry_leaves_with_the_last_turn_even_on_failure() {
        let first = super::turn(&TURNS, "a".into()).await;
        let second = tokio::spawn(async { super::turn(&TURNS, "a".into()).await });
        tokio::task::yield_now().await;
        drop(first);
        assert!(TURNS.lock().unwrap().contains_key("a"), "kept while another waits");
        drop(second.await.unwrap());
        assert!(TURNS.lock().unwrap().is_empty());
    }
}
