use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::OwnedMutexGuard;

pub type Turns = Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>;

/// Held while the run of `key` goes on; its entry leaves the map when no one else waits, whatever way the run ends. It keeps
/// its `Turns` alive: it is dropped where no application context is, so it cannot resolve them.
pub struct Turn {
    turns: Arc<Turns>,
    key: String,
    _held: OwnedMutexGuard<()>,
}

pub async fn turn(turns: &Arc<Turns>, key: String) -> Turn {
    let lock = turns.lock().unwrap().entry(key.clone()).or_default().clone();
    Turn {
        turns: turns.clone(),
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
    use std::sync::Arc;

    fn turns() -> Arc<super::Turns> {
        Arc::default()
    }

    fn spawn_turn(turns: &Arc<super::Turns>, key: &str) -> tokio::task::JoinHandle<super::Turn> {
        let (turns, key) = (turns.clone(), key.to_owned());
        tokio::spawn(async move { super::turn(&turns, key).await })
    }

    async fn settle() {
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn the_entry_leaves_with_the_last_turn_even_on_failure() {
        let turns = turns();
        let first = super::turn(&turns, "a".into()).await;
        let second = spawn_turn(&turns, "a");
        tokio::task::yield_now().await;
        drop(first);
        assert!(turns.lock().unwrap().contains_key("a"), "kept while another waits");
        drop(second.await.unwrap());
        assert!(turns.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_key_nobody_holds_is_taken_at_once_and_its_entry_leaves_after() {
        let turns = turns();
        let held = super::turn(&turns, "a".into()).await;
        assert!(turns.lock().unwrap().contains_key("a"));
        drop(held);
        assert!(turns.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_caller_waits_while_another_holds_the_same_key() {
        let turns = turns();
        let first = super::turn(&turns, "a".into()).await;
        let second = spawn_turn(&turns, "a");
        settle().await;
        assert!(!second.is_finished());
        drop(first);
        settle().await;
        assert!(second.is_finished());
    }

    #[tokio::test]
    async fn waiters_are_served_in_arrival_order() {
        let turns = turns();
        let first = super::turn(&turns, "a".into()).await;
        let early = spawn_turn(&turns, "a");
        settle().await;
        let late = spawn_turn(&turns, "a");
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
        let turns = turns();
        let first = super::turn(&turns, "a".into()).await;
        let waiter = spawn_turn(&turns, "a");
        settle().await;
        waiter.abort();
        settle().await;
        drop(first);
        assert!(turns.lock().unwrap().is_empty(), "the abandoned waiter kept the entry");
        drop(super::turn(&turns, "a".into()).await);
        assert!(turns.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn different_keys_do_not_wait_for_each_other() {
        let turns = turns();
        let _first = super::turn(&turns, "a".into()).await;
        let other = spawn_turn(&turns, "b");
        settle().await;
        assert!(other.is_finished());
    }
}
