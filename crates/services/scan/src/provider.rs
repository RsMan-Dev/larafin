use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the scan's `library:scan` command.
pub struct ScanServiceProvider;

impl ServiceProvider for ScanServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
