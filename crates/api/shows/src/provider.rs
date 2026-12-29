use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the show routes: next up and upcoming episodes, and a series' seasons and episodes.
pub struct ShowsServiceProvider;

impl ServiceProvider for ShowsServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
