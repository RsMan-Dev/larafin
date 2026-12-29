use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the trickplay playlist and tile routes.
pub struct TrickplayServiceProvider;

impl ServiceProvider for TrickplayServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
