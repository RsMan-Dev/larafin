//! The key-value store an extension keeps under its own id, and the settings the admin saved for it.

use laravel::time::ToSpan;

use crate::host::state::State;

impl State {
    pub(crate) async fn settings(&mut self) -> String {
        let merged = crate::extensions::host_settings(&self.id).await.unwrap_or_default();
        serde_json::to_string(&merged).unwrap_or_else(|_| "{}".into())
    }

    pub(crate) async fn get(&mut self, key: String) -> Option<Vec<u8>> {
        if key.starts_with(':') { None } else { crate::extensions::value(&self.id, &key).await.ok().flatten() }
    }

    pub(crate) async fn set(&mut self, key: String, value: Vec<u8>) {
        if !key.starts_with(':') {
            drop(crate::extensions::put(&self.id, &key, value).await);
        }
    }

    pub(crate) async fn delete(&mut self, key: String) {
        if !key.starts_with(':') {
            drop(crate::extensions::forget(&self.id, &key).await);
        }
    }

    pub(crate) async fn keys(&mut self, prefix: String) -> Vec<String> {
        let keys = crate::extensions::keys(&self.id, &prefix).await.unwrap_or_default();
        // The database may match without case: only the exact prefix counts.
        keys.into_iter().filter(|k| k.starts_with(&prefix) && !k.starts_with(':')).collect()
    }

    pub(crate) async fn values(&mut self, prefix: String) -> Vec<(String, Vec<u8>)> {
        let values = crate::extensions::values(&self.id, &prefix).await.unwrap_or_default();
        values.into_iter().filter(|(k, _)| k.starts_with(&prefix) && !k.starts_with(':')).collect()
    }

    pub(crate) async fn increment(&mut self, key: String, by: i64) -> i64 {
        if key.starts_with(':') {
            return 0;
        }
        let Ok(lock) = laravel::cache::lock(&self.cache_key(&format!("kv:{key}")), 10.seconds()) else { return 0 };
        let id = self.id.clone();
        lock.block(10.seconds())
            .get(|| async move {
                let current = crate::extensions::value(&id, &key).await?.and_then(|v| std::str::from_utf8(&v).ok()?.parse::<i64>().ok()).unwrap_or(0);
                let next = current.saturating_add(by);
                crate::extensions::put(&id, &key, next.to_string().into_bytes()).await?;
                Ok(next)
            })
            .await
            .unwrap_or(0)
    }
}
