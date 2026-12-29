//! The provider that registers the HLS services: the application names it once, and the crate's `#[singleton]` functions
//! are registered from it.

use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers this crate's services when the application boots.
pub struct HlsServiceProvider;

impl ServiceProvider for HlsServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
