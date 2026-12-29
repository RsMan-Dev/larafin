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

#[cfg(test)]
mod tests {
    use super::cache;
    use crate::env_of;

    #[test]
    fn the_cache_is_kept_in_the_database_when_no_store_is_named() {
        assert_eq!(cache(&env_of(&[])).default, "database");
    }

    #[test]
    fn a_named_cache_store_is_kept() {
        assert_eq!(cache(&env_of(&[("CACHE_STORE", "memory")])).default, "memory");
    }
}
