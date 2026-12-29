use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// The accounts' services: `DeviceTokens`, the request guard, and the listener that drops cached tokens around
/// writes to users and devices.
pub struct AccountsServiceProvider;

impl ServiceProvider for AccountsServiceProvider {
    fn register(&self, app: &mut Registrar) {
        // Also discovers the `#[listener]`s of this crate (`forget_tokens_around_write`, in `token_cache`).
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
