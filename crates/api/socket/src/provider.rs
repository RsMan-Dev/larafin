use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use crate::routes;

/// Registers the socket route, which the signed-in device opens.
pub struct SocketServiceProvider;

impl ServiceProvider for SocketServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.routing().api(routes::routes);
    }
}
