use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the maintenance routes: the log files, restart and shutdown.
pub struct MaintenanceServiceProvider;

impl ServiceProvider for MaintenanceServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
