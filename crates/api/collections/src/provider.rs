use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the collections' routes: `/Collections`, their items, and `/Items/{itemId}/Collections`.
pub struct CollectionsServiceProvider;

impl ServiceProvider for CollectionsServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
