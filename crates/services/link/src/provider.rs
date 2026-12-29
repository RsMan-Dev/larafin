//! The provider that registers the link's services: the application names it once, and the crate's `#[singleton]`
//! functions and attributes are registered from it.

use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers this crate's services when the application boots.
pub struct LinkServiceProvider;

impl ServiceProvider for LinkServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
