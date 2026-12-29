use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the extensions' services, listeners and the `ExternalIds` they declare.
pub struct ExtensionsServiceProvider;

impl ServiceProvider for ExtensionsServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
