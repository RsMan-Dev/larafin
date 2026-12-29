use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the routes that merge, split and list the versions of an item.
pub struct VersionsServiceProvider;

impl ServiceProvider for VersionsServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
