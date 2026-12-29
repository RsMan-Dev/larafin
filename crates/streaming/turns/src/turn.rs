use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::OwnedMutexGuard;

pub type Turns = Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>;

/// Held while the run of `key` goes on; its entry leaves the map when no one else waits, whatever way the run ends.
pub struct Turn {
    turns: &'static Turns,
    key: String,
    _held: OwnedMutexGuard<()>,
}

pub async fn turn(turns: &'static Turns, key: String) -> Turn {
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

    fn leaked_turns() -> &'static super::Turns {
        Box::leak(Box::default())
    }

    async fn settle() {
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
    }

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

    #[tokio::test]
    async fn a_key_nobody_holds_is_taken_at_once_and_its_entry_leaves_after() {
        let turns = leaked_turns();
        let held = super::turn(turns, "a".into()).await;
        assert!(turns.lock().unwrap().contains_key("a"));
        drop(held);
        assert!(turns.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_caller_waits_while_another_holds_the_same_key() {
        let turns = leaked_turns();
        let first = super::turn(turns, "a".into()).await;
        let second = tokio::spawn(super::turn(turns, "a".into()));
        settle().await;
        assert!(!second.is_finished());
        drop(first);
        settle().await;
        assert!(second.is_finished());
    }

    #[tokio::test]
    async fn waiters_are_served_in_arrival_order() {
        let turns = leaked_turns();
        let first = super::turn(turns, "a".into()).await;
        let early = tokio::spawn(super::turn(turns, "a".into()));
        settle().await;
        let late = tokio::spawn(super::turn(turns, "a".into()));
        settle().await;
        drop(first);
        settle().await;
        assert!(early.is_finished());
        assert!(!late.is_finished(), "only the first waiter gets the key");
        let early_turn = early.await.unwrap();
        settle().await;
        assert!(!late.is_finished(), "the key stays with the first waiter until it leaves");
        drop(early_turn);
        settle().await;
        assert!(late.is_finished());
    }

    #[tokio::test]
    async fn a_waiter_that_gives_up_leaves_the_key_free() {
        let turns = leaked_turns();
        let first = super::turn(turns, "a".into()).await;
        let waiter = tokio::spawn(super::turn(turns, "a".into()));
        settle().await;
        waiter.abort();
        settle().await;
        drop(first);
        assert!(turns.lock().unwrap().is_empty(), "the abandoned waiter kept the entry");
        drop(super::turn(turns, "a".into()).await);
        assert!(turns.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn different_keys_do_not_wait_for_each_other() {
        let turns = leaked_turns();
        let _first = super::turn(turns, "a".into()).await;
        let other = tokio::spawn(super::turn(turns, "b".into()));
        settle().await;
        assert!(other.is_finished());
    }
}
