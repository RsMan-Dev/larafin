//! Registers the DLNA routes with the server's routing.

use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the DLNA routes; the SSDP listener starts on a tick of the server instead.
pub struct DlnaServiceProvider;

impl ServiceProvider for DlnaServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
