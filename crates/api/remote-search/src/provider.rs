use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the remote search's routes: the search of a kind, and the apply of a chosen match.
pub struct RemoteSearchServiceProvider;

impl ServiceProvider for RemoteSearchServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
