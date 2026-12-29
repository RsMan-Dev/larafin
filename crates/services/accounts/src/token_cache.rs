//! The users and devices each token was read as, kept for a while, and dropped around every write that can change them.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use laravel::container::singleton;
use laravel::event::{Event, listener};

use larafin_db::{AccountChanging, Device, User};

/// Each token's user and device, read once per [`TTL`]. Cleared by [`forget`] after every write to `users` or `devices`.
type Cached = std::collections::HashMap<String, (User, Device, Instant)>;

/// The tokens' state of this process. A service, not a static: every application keeps its own, and the model hooks
/// and the request guard reach it through the container.
#[derive(Default)]
pub(crate) struct TokenCache {
    cache: std::sync::RwLock<Cached>,
    /// Bumped by [`forget`]: a lookup that read before a write is not stored after it.
    generation: AtomicU64,
    /// Model hooks call [`forget`] before their write lands: nothing is stored until this instant has passed.
    quiet_until: std::sync::Mutex<Option<Instant>>,
    /// When each token's device last had its date written, in seconds.
    pub(crate) touched: std::sync::Mutex<std::collections::HashMap<String, i64>>,
}

#[singleton]
async fn token_cache() -> laravel::Result<TokenCache> {
    Ok(TokenCache::default())
}

const QUIET: Duration = Duration::from_secs(2);

const TTL: Duration = Duration::from_secs(30);

/// Dropped, not evicted, past this many tokens.
const MAX_ENTRIES: usize = 4096;

impl TokenCache {
    pub(crate) fn cached(&self, hash: &str) -> Option<(User, Device)> {
        let cache = self.cache.read().unwrap();
        let (user, device, at) = cache.get(hash)?;
        (at.elapsed() <= TTL).then(|| (user.clone(), device.clone()))
    }

    /// Drops every cached token and opens the quiet window, the same way for a write's hook and for a commit.
    fn clear(&self) {
        *self.quiet_until.lock().unwrap() = Some(Instant::now() + QUIET);
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.cache.write().unwrap().clear();
    }
}

/// The user and device a token belongs to, from the cache or else read and kept. A token with no device,
/// or whose user is gone, resolves to nothing, and nothing is kept.
pub(crate) async fn resolve(hash: String) -> laravel::Result<Option<(User, Device)>> {
    let tokens = laravel::resolve::<TokenCache>().await?;
    if let Some(hit) = tokens.cached(&hash) {
        return Ok(Some(hit));
    }
    let generation = tokens.generation.load(Ordering::SeqCst);
    let Some(device) = Device::first_where(Device::access_token.eq(hash.clone())).await? else { return Ok(None) };
    let Some(user) = User::find(device.user_id).await? else { return Ok(None) };
    let quiet = tokens.quiet_until.lock().unwrap().is_some_and(|until| Instant::now() < until);
    let mut cache = tokens.cache.write().unwrap();
    if !quiet && tokens.generation.load(Ordering::SeqCst) == generation {
        if cache.len() >= MAX_ENTRIES {
            cache.clear();
        }
        cache.insert(hash, (user.clone(), device.clone(), Instant::now()));
    }
    Ok(Some((user, device)))
}

/// Drops every cached token. Call it after a write to `users` or `devices` has committed, so that a read
/// made before the write cannot be kept after it.
pub async fn forget() -> laravel::Result<()> {
    laravel::resolve::<TokenCache>().await?.clear();
    Ok(())
}

/// For model hooks, which run before the write: forget now, and again once the surrounding transaction commits.
async fn forget_around_write() -> laravel::Result<()> {
    // Resolved here, inside the dispatch, so the commit callback, which runs later, holds the service itself.
    let tokens = laravel::resolve::<TokenCache>().await?;
    tokens.clear();
    laravel::db::after_commit(move || async move {
        tokens.clear();
        Ok(())
    })
    .await
}

/// The models' hooks dispatch `AccountChanging` before their write: the listener runs inside that dispatch, so
/// the cache is dropped before the write, and its error stops the write.
#[listener(at_dispatch)]
async fn forget_tokens_around_write(_: Event<AccountChanging>) -> laravel::Result<()> {
    forget_around_write().await
}
