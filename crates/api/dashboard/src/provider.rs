use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the dashboard's routes: the settings, the devices and sessions, the storage, the activity log and the API keys.
pub struct DashboardServiceProvider;

impl ServiceProvider for DashboardServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
