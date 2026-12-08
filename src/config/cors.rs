use laravel::config;
use laravel::config::cors::{Allowed, Cors};
use laravel::time::ToSpan;

#[config::section]
fn cors() -> Cors {
    Cors {
        paths: vec!["*".to_owned()],
        methods: Allowed::Any,
        // The dashboard's CorsHosts, read at boot as Jellyfin does; `*` allows any.
        origins: crate::jellyfin::access::cors_hosts().map_or(Allowed::Any, |h| Allowed::Only(h.iter().filter_map(|o| o.parse().ok()).collect())),
        origin_patterns: Vec::new(),
        headers: Allowed::Any,
        exposed_headers: Vec::new(),
        max_age: Some(0.seconds().into()),
        credentials: false,
    }
}
