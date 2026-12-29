use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the discovery's services when the application boots: the flag that says it started.
pub struct DiscoveryServiceProvider;

impl ServiceProvider for DiscoveryServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
