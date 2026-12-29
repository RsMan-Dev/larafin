use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the routes of the live TV timers, series timers and recordings.
pub struct RecordingsServiceProvider;

impl ServiceProvider for RecordingsServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
