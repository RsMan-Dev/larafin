use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the providers' route, `GET /Libraries/AvailableOptions`.
pub struct ProvidersServiceProvider;

impl ServiceProvider for ProvidersServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
