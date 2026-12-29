use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// The preferences' services, registered from the crate: the `Preferences` singleton.
pub struct PreferencesServiceProvider;

impl ServiceProvider for PreferencesServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
