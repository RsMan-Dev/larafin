use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the items routes: the library folders, the listings, the latest and the resume lists.
pub struct ItemsServiceProvider;

impl ServiceProvider for ItemsServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
