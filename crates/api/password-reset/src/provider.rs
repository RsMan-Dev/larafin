use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use crate::routes;

/// Registers the forgotten-password routes.
pub struct PasswordResetServiceProvider;

impl ServiceProvider for PasswordResetServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.routing().api(routes::routes);
    }
}
