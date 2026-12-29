use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use crate::routes;

/// Registers the first-run wizard's routes.
pub struct StartupServiceProvider;

impl ServiceProvider for StartupServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.routing().api(routes::routes);
    }
}
