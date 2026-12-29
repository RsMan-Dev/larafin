use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the browse routes: the names, the filters and counts, the intros and theme media, the search hints.
pub struct BrowseServiceProvider;

impl ServiceProvider for BrowseServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
