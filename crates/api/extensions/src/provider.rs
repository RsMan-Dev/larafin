use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the routes of the extensions.
pub struct ExtensionsApiServiceProvider;

impl ServiceProvider for ExtensionsApiServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
