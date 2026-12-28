use laravel::config::cache::Cache;
use laravel::config::{self, Env};

/// The server and its worker are two processes: a task's progress, its result and its cancellation pass from one to the other
/// through the cache, which the framework keeps in each one's memory unless told otherwise.
#[config::section]
fn cache(env: &Env) -> Cache {
    let mut cache = Cache::from_env(env);
    if env.get::<String>("CACHE_STORE").is_none() {
        cache.default = "database".to_owned();
    }
    cache
}
