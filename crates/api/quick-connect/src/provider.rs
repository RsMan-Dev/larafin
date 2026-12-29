use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use crate::routes;

/// Registers the Quick Connect routes.
pub struct QuickConnectServiceProvider;

impl ServiceProvider for QuickConnectServiceProvider {
    fn register(&self, app: &mut Registrar) {
        // Also discovers the `#[singleton]` of this crate (`waiting`, in `live`).
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(routes::routes);
    }
}
