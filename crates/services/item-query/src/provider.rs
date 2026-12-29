use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the `#[singleton]` of the server settings this crate defines.
pub struct ItemQueryServiceProvider;

impl ServiceProvider for ItemQueryServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
