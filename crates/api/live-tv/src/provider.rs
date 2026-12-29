use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;

/// Registers the routes of Live TV: the tuners and guide providers, the channels and programmes, and the streams.
pub struct LiveTvApiServiceProvider;

impl ServiceProvider for LiveTvApiServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.discover(env!("CARGO_CRATE_NAME"));
        app.routing().api(crate::routes::routes);
    }
}
