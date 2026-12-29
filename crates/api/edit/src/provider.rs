use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the metadata editor's routes: an admin edits an item, its images, its content type and its refresh.
pub struct EditServiceProvider;

impl ServiceProvider for EditServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
