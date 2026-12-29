use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

use crate::routes;

/// Registers the localization routes.
pub struct LocalizationServiceProvider;

impl ServiceProvider for LocalizationServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.routing().api(routes::routes);
    }
}
