use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the small routes: the clock, the folders, the downloads, the extras, the legacy playing reports.
pub struct ExtrasServiceProvider;

impl ServiceProvider for ExtrasServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
