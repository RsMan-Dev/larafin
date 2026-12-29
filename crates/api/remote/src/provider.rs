use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the remote control's routes: the playback, general and display commands, the users of a session, and the capabilities and viewing a session reports.
pub struct RemoteServiceProvider;

impl ServiceProvider for RemoteServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
