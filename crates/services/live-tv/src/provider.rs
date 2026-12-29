//! The provider that registers Live TV's services: the application names it once, and the crate's `#[listener]`
//! functions are registered from it.

use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers this crate's services when the application boots.
pub struct LiveTvServiceProvider;

impl ServiceProvider for LiveTvServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
