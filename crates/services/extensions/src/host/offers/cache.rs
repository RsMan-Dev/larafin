//! The cache, the locks and the rate limits an extension shares, each key kept under its own id.

use std::time::Duration;

use laravel::time::ToSpan;

use crate::host::state::State;

impl State {
    pub(crate) async fn cache_get(&mut self, key: String) -> Option<String> {
        laravel::cache::get(&self.cache_key(&key)).await.ok().flatten()
    }

    pub(crate) async fn cache_put(&mut self, key: String, value: String, seconds: u32) {
        drop(laravel::cache::put(&self.cache_key(&key), value, i64::from(seconds).seconds()).await);
    }

    pub(crate) async fn cache_forget(&mut self, key: String) {
        drop(laravel::cache::forget(&self.cache_key(&key)).await);
    }

    pub(crate) async fn cache_add(&mut self, key: String, value: String, seconds: u32) -> bool {
        laravel::cache::add(&self.cache_key(&key), value, i64::from(seconds).seconds()).await.unwrap_or(false)
    }

    pub(crate) async fn cache_increment(&mut self, key: String, by: i64, seconds: u32) -> i64 {
        laravel::cache::increment_or_add(&self.cache_key(&key), by, i64::from(seconds).seconds()).await.unwrap_or(0)
    }

    pub(crate) async fn lock(&mut self, name: String, seconds: u32) -> Option<String> {
        let lock = laravel::cache::lock(&self.cache_key(&name), i64::from(seconds).seconds()).ok()?;
        match lock.acquire().await {
            Ok(true) => Some(lock.owner().to_owned()),
            _ => None,
        }
    }

    pub(crate) async fn unlock(&mut self, name: String, owner: String) {
        if let Ok(lock) = laravel::cache::restore_lock(&self.cache_key(&name), &owner) {
            drop(lock.release().await);
        }
    }

    pub(crate) async fn throttle(&mut self, key: String, max: u32, seconds: u32) -> Option<u32> {
        let limit = laravel::rate_limit::Limit::per(max.max(1), i64::from(seconds.max(1)).seconds());
        match laravel::rate_limit::attempt(&self.cache_key(&key), limit).await {
            Ok(Err(refused)) => Some(refused.retry_after().as_secs_f64().ceil().max(1.0) as u32),
            _ => None,
        }
    }

    pub(crate) async fn wait_turn(&mut self, key: String, max: u32, seconds: u32, within: u32) -> bool {
        let limit = laravel::rate_limit::Limit::per(max.max(1), i64::from(seconds.max(1)).seconds());
        let deadline = tokio::time::Instant::now() + Duration::from_secs(within.into());
        loop {
            let wait = match laravel::rate_limit::attempt(&self.cache_key(&key), limit).await {
                Ok(Err(refused)) => Duration::from_secs_f64(refused.retry_after().as_secs_f64()).max(Duration::from_millis(50)),
                // a cache that fails does not hold the extension back: the API's own refusal still stops it
                _ => return true,
            };
            if tokio::time::Instant::now() + wait > deadline {
                return false;
            }
            tokio::time::sleep(wait).await;
        }
    }
}
