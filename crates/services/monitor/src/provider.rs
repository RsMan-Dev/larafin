use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the monitor's services when the application boots: the flag that says it started.
pub struct MonitorServiceProvider;

impl ServiceProvider for MonitorServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
    }
}
