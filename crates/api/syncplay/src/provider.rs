use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the SyncPlay routes: the groups, their playback, their queue and their modes.
pub struct SyncPlayApiServiceProvider;

impl ServiceProvider for SyncPlayApiServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
