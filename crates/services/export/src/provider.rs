//! The service provider of the export: it makes the framework find the `jellyfin:export` command.

use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the `jellyfin:export` command: the framework finds a crate's command functions only through its provider.
pub struct ExportServiceProvider;

impl ServiceProvider for ExportServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
