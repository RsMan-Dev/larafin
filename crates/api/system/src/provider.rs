use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the system's routes: the server's information, its branding, the library refresh and updates, and the bitrate test.
pub struct SystemServiceProvider;

impl ServiceProvider for SystemServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
