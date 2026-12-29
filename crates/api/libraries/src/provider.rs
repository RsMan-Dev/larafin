use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the `/Library` and `/Environment` routes.
pub struct LibrariesServiceProvider;

impl ServiceProvider for LibrariesServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
