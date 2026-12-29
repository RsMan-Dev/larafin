//! The service provider of the import: it makes the framework find the `jellyfin:import` command.

use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the `jellyfin:import` command: the framework finds a crate's command functions only through its provider.
pub struct ImportServiceProvider;

impl ServiceProvider for ImportServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
